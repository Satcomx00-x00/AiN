//! Dictation: hold or tap a shortcut, speak, and the words land where the cursor is.
//! Speech is recognized on this machine through sherpa-onnx (as Orca does), by the model the user
//! picks (Parakeet, Whisper, SenseVoice, Moonshine); nothing leaves the computer. Each model is
//! downloaded once, when the user asks. Or, when the user picks one of their AI providers instead
//! (`crate::providers`), each chunk is sent to its speech-to-text model.
//!
//! A worker thread owns the microphone stream. While listening it feeds 16 kHz audio to a
//! decoder thread in 30 s chunks, so long dictations are mostly transcribed by the time they end.
//! The text is then typed at the cursor (`windows.rs`; on macOS and Linux, the platform's key
//! helpers), or put on the clipboard when the system won't let us type: macOS until the user allows
//! Accessibility access, Wayland without `wtype` or `ydotool`, X11 without `xdotool`.

mod chunk;
mod engine;
mod model;
#[cfg(windows)]
mod windows;

use std::{
    sync::{Arc, atomic::AtomicU64},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    live::Live,
    lock,
    microphone::{self, Microphone},
    models::{ModelInfo, ModelStore},
    worker::Worker,
};
use crate::{
    Core, Event, Res,
    popup::{self, ActionKind},
    settings::{self, SettingsChanged},
};

const FEATURE: &str = "dictation";
/// The command whose shortcut drives dictation.
const COMMAND: &str = "dictation.toggle";
const TICK: Duration = Duration::from_millis(50);
/// A forgotten dictation stops by itself.
const MAX_SECONDS: f32 = 300.0;
/// The model takes about 1 GB of memory; it is let go after this long unused.
const KEEP_WARM: Duration = Duration::from_secs(10 * 60);

/// The microphone the settings pick, or `None` for the system's default one.
pub fn chosen_microphone(settings: &Value) -> Option<String> {
    settings::option(settings, FEATURE, "microphone").and_then(Value::as_str).filter(|id| !id.is_empty()).map(str::to_string)
}

/// How the text reached the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Delivery {
    /// Typed at the cursor.
    Typed,
    /// Put on the clipboard, to paste.
    Copied,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    /// The shortcut fired but the model isn't downloaded.
    NeedsModel,
    Listening {
        level: f32,
        seconds: f32,
    },
    Transcribing,
    Done {
        text: String,
        /// How the text was handed over; none when nothing was heard.
        delivery: Option<Delivery>,
    },
    Error {
        message: String,
    },
}

/// The dictation's phase, sent on every change (the level updates ~20×/s while listening).
#[derive(Debug, Clone, Serialize)]
pub struct PhaseChanged(pub Phase);
impl crate::Event for PhaseChanged {}

/// The speech model's status, sent as it changes (and as it downloads).
#[derive(Debug, Clone, Serialize)]
pub struct ModelChanged(pub ModelInfo);
impl crate::Event for ModelChanged {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Command {
    Start,
    Stop,
    Toggle,
    Cancel,
}

/// Shared between the commands, the worker and the decoder threads.
struct Shared {
    phase: Live<Phase>,
    /// The chosen speech model, its download, and the loaded recognizer.
    models: Arc<ModelStore<model::Model, sherpa_onnx::OfflineRecognizer>>,
    /// Bumped by every start and cancel, so a stale decoder's result is thrown away.
    session: AtomicU64,
}

impl Shared {
    fn publish(&self, app: &Core, phase: Phase) {
        if self.phase.set(phase.clone()) {
            PhaseChanged(phase).emit(app);
        }
    }
}

/// Speech to text at the cursor. `PhaseChanged` follows a dictation; `ModelChanged` its model.
pub struct Dictation {
    core: Core,
    shared: Arc<Shared>,
    worker: Worker<Command>,
}

/// Types `text` where the cursor is; false where the system doesn't let us.
fn type_text(text: &str) -> bool {
    #[cfg(windows)]
    {
        windows::type_text(text);
        true
    }
    #[cfg(target_os = "macos")]
    return crate::platform::macos::keys::type_text(text);
    #[cfg(target_os = "linux")]
    return crate::platform::linux::keys::type_text(text);
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = text;
        false
    }
}

/// Hands the recognized text over: typed at the cursor where the OS allows it, else copied, and
/// pasted where only a paste key can be pressed.
fn deliver(app: &Core, text: &str) -> Delivery {
    if type_text(text) {
        return Delivery::Typed;
    }
    let copied = match app.try_state::<super::clipboard::Clipboard>().map(|c| c.copy(text.to_string())) {
        Some(Ok(())) => true,
        Some(Err(e)) => {
            eprintln!("island: dictation: couldn't copy the text: {e}");
            false
        }
        None => false,
    };
    if copied && paste_copied() {
        return Delivery::Typed;
    }
    Delivery::Copied
}

/// Presses the paste key where typing isn't possible but that is (ydotool on GNOME).
fn paste_copied() -> bool {
    #[cfg(target_os = "linux")]
    {
        // Lets the compositor see the new clipboard before the target app asks for it.
        std::thread::sleep(Duration::from_millis(80));
        crate::platform::linux::keys::paste(None)
    }
    #[cfg(not(target_os = "linux"))]
    false
}

/// The speech models on offer, the default first: what the "model" option stores for each, and
/// its download size in bytes.
pub fn models() -> Vec<(&'static str, u64)> {
    model::MODELS.iter().map(|model| (model.id, model.total_size())).collect()
}

/// The microphones connected now. Listing devices can take a moment: call it off the main thread.
pub fn microphones() -> Vec<Microphone> {
    microphone::list()
}

impl Dictation {
    pub fn state(&self) -> Phase {
        self.shared.phase.get()
    }

    pub fn model_status(&self) -> ModelInfo {
        self.shared.models.info()
    }

    /// Shows the model's folder (or the nearest one that exists) in the file manager.
    pub fn open_model_dir(&self) -> Res<()> {
        crate::platform::reveal(&self.shared.models.existing_dir())?;
        Ok(())
    }

    pub fn control(&self, command: Command) -> Res<()> {
        self.worker.send(command)
    }

    /// Starts downloading the model in the background; progress arrives as `ModelChanged` events.
    pub fn download_model(&self) -> Res<()> {
        self.shared.models.download(self.core.clone())?;
        Ok(())
    }

    /// Stops a download in progress, or deletes the downloaded model.
    pub fn delete_model(&self) -> Res<()> {
        self.shared.models.remove(&self.core)?;
        Ok(())
    }
}

/// What a shortcut event means for dictation. "Hold to talk" listens while the keys are held;
/// otherwise each press toggles.
pub fn command_for(kind: ActionKind, hold: bool) -> Option<Command> {
    use ActionKind::*;
    match kind {
        Tap => Some(Command::Toggle),
        Press if hold => Some(Command::Start),
        Press => Some(Command::Toggle),
        Release if hold => Some(Command::Stop),
        Release => None,
    }
}

fn on_shortcut(app: &Core, action: &popup::Action) {
    if action.command != COMMAND {
        return;
    }
    let hold = settings::option(&settings::current(app), FEATURE, "mode").and_then(Value::as_str) == Some("hold");
    if let Some(command) = command_for(action.kind, hold)
        && let Err(e) = app.state::<Dictation>().and_then(|dictation| dictation.worker.send(command))
    {
        eprintln!("island: dictation: {e}");
    }
}

fn spawn(app: Core, shared: Arc<Shared>) -> std::io::Result<Worker<Command>> {
    super::worker::spawn("dictation", TICK, engine::Mic::default, move |mic, command| mic.step(&app, &shared, command))
}

pub fn init(core: &Core) -> std::io::Result<Arc<Dictation>> {
    let default_dir = core.paths().data.join("models");
    let emit = |core: &Core, info| ModelChanged(info).emit(core);
    let models = Arc::new(ModelStore::new(FEATURE, model::MODELS, &settings::current(core), default_dir, emit, engine::load));
    models.preload();
    let shared = Arc::new(Shared { phase: Live::new(Phase::Idle), models, session: AtomicU64::new(0) });
    let worker = spawn(core.clone(), Arc::clone(&shared))?;
    let (handle, followed) = (core.clone(), Arc::clone(&shared));
    SettingsChanged::listen_any(core, move |event| followed.models.follow_settings(&handle, &event.0));
    let dictation = core.manage(Dictation { core: core.clone(), shared, worker });
    let handle = core.clone();
    popup::Action::listen_any(core, move |action| on_shortcut(&handle, action));
    Ok(dictation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ActionKind::*;

    #[test]
    fn hold_listens_while_held_and_toggle_on_each_press() {
        assert_eq!(command_for(Press, true), Some(Command::Start));
        assert_eq!(command_for(Release, true), Some(Command::Stop));
        assert_eq!(command_for(Press, false), Some(Command::Toggle));
        assert_eq!(command_for(Release, false), None);
        assert_eq!(command_for(Tap, true), Some(Command::Toggle));
    }

    #[test]
    fn reads_the_chosen_model_and_folder() {
        let default = std::env::temp_dir().join("island-default");
        let chosen = std::env::temp_dir().join("island-chosen");
        let store = |settings| ModelStore::<_, ()>::new(FEATURE, model::MODELS, &settings, default.clone(), |_, _| {}, |_, _| Ok(()));
        let settings = serde_json::json!({ "options": { "dictation": { "model": "whisper-base", "modelDir": chosen.to_str() } } });
        assert_eq!(store(settings).chosen().1, chosen.join("whisper-base-int8"));
        assert_eq!(store(serde_json::json!({})).chosen().1, default.join("parakeet-tdt-0.6b-v3-int8"));
    }

    #[test]
    fn reads_the_chosen_microphone() {
        let with = |id: &str| serde_json::json!({ "options": { "dictation": { "microphone": id } } });
        assert_eq!(chosen_microphone(&with("wasapi:{0.0.1}")).as_deref(), Some("wasapi:{0.0.1}"));
        assert_eq!(chosen_microphone(&with("")), None, "empty means the system's default");
        assert_eq!(chosen_microphone(&serde_json::json!({})), None);
    }

    #[test]
    fn phases_serialize_for_the_page() {
        let json = serde_json::to_value(Phase::Listening { level: 0.5, seconds: 2.0 }).unwrap();
        assert_eq!(json, serde_json::json!({ "phase": "listening", "level": 0.5, "seconds": 2.0 }));
        assert_eq!(serde_json::to_value(Phase::NeedsModel).unwrap(), serde_json::json!({ "phase": "needsModel" }));
        let done = serde_json::to_value(Phase::Done { text: "Hi".into(), delivery: Some(Delivery::Copied) }).unwrap();
        assert_eq!(done, serde_json::json!({ "phase": "done", "text": "Hi", "delivery": "copied" }));
    }
}
