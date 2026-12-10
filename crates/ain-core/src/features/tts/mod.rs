//! Read aloud: select text anywhere, press a shortcut, and it is read out loud. Speech is written on
//! this machine through sherpa-onnx (Kokoro, Kitten, Piper voices), by the model the user picks;
//! nothing leaves the computer. Each model is downloaded once, when the user asks. Or, when the user
//! picks one of their AI providers instead (`crate::providers`), its text-to-speech model reads.
//!
//! A worker thread owns the speakers. Each reading gets a thread that writes the speech a sentence
//! at a time, so it starts after the first sentence rather than once the whole text is written.
//! The selection comes from `common/selection.rs`, the model and its download from `common/models.rs`.

mod engine;
mod model;

use std::{
    sync::{Arc, atomic::AtomicU64},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::common::{
    live::Live,
    lock,
    models::{ModelInfo, ModelStore},
    worker::Worker,
};
use crate::{
    Core, Event, Res,
    popup::{self, ActionKind},
    settings::{self, SettingsChanged},
};

const FEATURE: &str = "tts";
/// The command whose shortcut reads the selection.
const COMMAND: &str = "tts.read";
const TICK: Duration = Duration::from_millis(50);
/// A voice takes a few hundred MB of memory; it is let go after this long unused.
const KEEP_WARM: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    /// The shortcut fired but the model isn't downloaded.
    NeedsModel,
    /// The shortcut fired but no text is selected (or it couldn't be read).
    NothingSelected,
    /// Loading the voice and writing the first sentence.
    Preparing,
    Speaking {
        text: String,
    },
    Error {
        message: String,
    },
}

/// The reading's phase, sent on every change.
#[derive(Debug, Clone, Serialize)]
pub struct PhaseChanged(pub Phase);
impl crate::Event for PhaseChanged {}

/// The voice model's status, sent as it changes (and as it downloads).
#[derive(Debug, Clone, Serialize)]
pub struct ModelChanged(pub ModelInfo);
impl crate::Event for ModelChanged {}

/// `toggle` reads the selection, or stops reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Command {
    Toggle,
    Stop,
}

/// What the speaker worker is asked.
enum Request {
    Toggle,
    Stop,
    Say(String),
}

impl From<Command> for Request {
    fn from(command: Command) -> Self {
        match command {
            Command::Toggle => Self::Toggle,
            Command::Stop => Self::Stop,
        }
    }
}

/// Shared between the commands, the worker and the writer threads.
struct Shared {
    phase: Live<Phase>,
    /// The chosen voice model, its download, and the loaded voice.
    models: Arc<ModelStore<model::Model, sherpa_onnx::OfflineTts>>,
    /// Bumped by every reading and stop, so a stale writer stops writing.
    session: AtomicU64,
}

impl Shared {
    fn publish(&self, app: &Core, phase: Phase) {
        if self.phase.set(phase.clone()) {
            PhaseChanged(phase).emit(app);
        }
    }
}

/// The voice models on offer, the default first: what the "model" option stores for each, and
/// its download size in bytes, roughly.
pub fn models() -> Vec<(&'static str, u64)> {
    model::MODELS.iter().map(|model| (model.id, model.size)).collect()
}

/// Reading the selection out loud. `PhaseChanged` follows a reading; `ModelChanged` its voice.
pub struct Tts {
    core: Core,
    shared: Arc<Shared>,
    worker: Worker<Request>,
}

impl Tts {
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
        self.worker.send(command.into())
    }

    /// Reads `text` out loud, instead of the selection: to read something again, or to try a voice.
    pub fn speak(&self, text: String) -> Res<()> {
        self.worker.send(Request::Say(text))
    }

    /// Reads `text` aloud for another feature (the cockpit's replies), with the voice the user picked;
    /// nothing when reading isn't set up.
    pub fn say(&self, text: &str) -> Res<()> {
        let engine = crate::providers::chosen(&settings::current(&self.core), FEATURE);
        let ready = match engine {
            Ok(crate::providers::Engine::Local) => self.shared.models.ready(),
            Ok(_) => true,
            Err(_) => false,
        };
        if ready { self.worker.send(Request::Say(text.to_owned())) } else { Ok(()) }
    }

    /// Stops reading, e.g. because the user started talking.
    pub fn hush(&self) -> Res<()> {
        self.worker.send(Request::Stop)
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

/// What a shortcut event means for reading: each press reads the selection, or stops.
pub fn command_for(kind: ActionKind) -> Option<Command> {
    match kind {
        ActionKind::Press | ActionKind::Tap => Some(Command::Toggle),
        ActionKind::Release => None,
    }
}

fn on_shortcut(app: &Core, action: &popup::Action) {
    if action.command != COMMAND {
        return;
    }
    if let Some(command) = command_for(action.kind)
        && let Err(e) = app.state::<Tts>().and_then(|tts| tts.worker.send(command.into()))
    {
        eprintln!("island: tts: {e}");
    }
}

fn spawn(app: Core, shared: Arc<Shared>) -> std::io::Result<Worker<Request>> {
    crate::common::worker::spawn(
        "tts",
        TICK,
        || engine::Speaker::new(crate::common::selection::selected),
        move |speaker, request| speaker.step(&app, &shared, request),
    )
}

pub fn init(core: &Core) -> std::io::Result<Arc<Tts>> {
    let default_dir = core.paths().data.join("models");
    let emit = |core: &Core, info| ModelChanged(info).emit(core);
    let models = Arc::new(ModelStore::new(FEATURE, model::MODELS, &settings::current(core), default_dir, emit, engine::load));
    models.preload();
    let shared = Arc::new(Shared { phase: Live::new(Phase::Idle), models, session: AtomicU64::new(0) });
    let worker = spawn(core.clone(), Arc::clone(&shared))?;
    let (handle, followed) = (core.clone(), Arc::clone(&shared));
    SettingsChanged::listen_any(core, move |event| followed.models.follow_settings(&handle, &event.0));
    let tts = core.manage(Tts { core: core.clone(), shared, worker });
    let handle = core.clone();
    popup::Action::listen_any(core, move |action| on_shortcut(&handle, action));
    Ok(tts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_press_reads_or_stops() {
        assert_eq!(command_for(ActionKind::Press), Some(Command::Toggle));
        assert_eq!(command_for(ActionKind::Tap), Some(Command::Toggle));
        assert_eq!(command_for(ActionKind::Release), None);
    }

    #[test]
    fn defaults_to_the_first_voice_model() {
        let store = ModelStore::<_, ()>::new(FEATURE, model::MODELS, &serde_json::json!({}), "models".into(), |_, _| {}, |_, _| Ok(()));
        assert!(store.chosen().1.ends_with("kokoro-en-v0_19"));
    }

    #[test]
    fn phases_serialize_for_the_page() {
        let speaking = serde_json::to_value(Phase::Speaking { text: "Hi".into() }).unwrap();
        assert_eq!(speaking, serde_json::json!({ "phase": "speaking", "text": "Hi" }));
        assert_eq!(serde_json::to_value(Phase::NothingSelected).unwrap(), serde_json::json!({ "phase": "nothingSelected" }));
    }
}
