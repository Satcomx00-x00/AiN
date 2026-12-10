//! Spelling: select text anywhere, press a shortcut, and its mistakes are corrected in place, in
//! French or English. On this machine, a small language model corrects spelling and grammar
//! (`llm.rs`, run by llama.cpp); Hunspell dictionaries (read by spellbook, in Rust) fix misspelled
//! words one by one when it can't (`dictionaries.rs`). Nothing leaves the computer; the model is
//! downloaded once, when the user asks, the dictionaries are built into the app. Or, when the user
//! picks one of their AI providers instead (`crate::providers`), its chat model corrects, the
//! dictionaries still taking over on failure.
//!
//! A worker thread runs each correction, one at a time: the selection comes from
//! `common/selection.rs`, the corrected text is typed over it (`common/delivery`).

mod dictionaries;
mod engine;
mod llm;
mod speller;

use std::{sync::Arc, time::Duration};

use serde::{Deserialize, Serialize};

pub use crate::common::delivery::Delivery;
use crate::common::{
    live::Live,
    models::{Downloadable, ModelInfo, ModelStore},
    worker::Worker,
};
use crate::{
    Core, Error, Event, Res,
    popup::{self, ActionKind},
    providers,
    settings::{self, SettingsChanged},
};

const FEATURE: &str = "spelling";
/// The command whose shortcut corrects the selection.
const COMMAND: &str = "spelling.fix";
/// How often the worker looks for the model and dictionaries gone cold.
const TICK: Duration = Duration::from_secs(1);
/// The model takes about a GB of memory, the dictionaries some tens of MB; they are let go after this long unused.
const KEEP_WARM: Duration = Duration::from_secs(10 * 60);
/// A selection, not a book: suggestions take a while for each misspelled word.
const MAX_CHARS: usize = 20_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    /// The shortcut fired but no text is selected (or it couldn't be read).
    NothingSelected,
    Checking,
    Done {
        original: String,
        corrected: String,
        /// How many words changed; none when the text was right.
        fixes: u32,
        by: Corrector,
        /// How the correction was handed over; none when there was nothing to correct.
        delivery: Option<Delivery>,
    },
    Error {
        message: String,
    },
}

/// The correction's phase, sent on every change.
#[derive(Debug, Clone, Serialize)]
pub struct PhaseChanged(pub Phase);
impl Event for PhaseChanged {}

/// The language model's status, sent as it changes (and as it downloads).
#[derive(Debug, Clone, Serialize)]
pub struct ModelChanged(pub ModelInfo);
impl Event for ModelChanged {}

/// What corrected a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Corrector {
    /// The provider's chat model.
    Provider,
    /// The language model on this machine.
    Model,
    /// The dictionaries, word by word.
    Dictionaries,
}

/// A text after correction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Correction {
    pub text: String,
    /// How many words changed.
    pub fixes: u32,
    pub by: Corrector,
}

/// What the worker is asked.
enum Request {
    /// Correct the selection.
    Fix,
}

/// Shared between the commands and the worker.
struct Shared {
    phase: Live<Phase>,
    /// The language model, first choice on this machine.
    model: Arc<ModelStore<llm::Model, llm::Llm>>,
    /// The bundled dictionaries, the fallback.
    dictionaries: dictionaries::Dictionaries,
}

impl Shared {
    fn publish(&self, app: &Core, phase: Phase) {
        if self.phase.set(phase.clone()) {
            PhaseChanged(phase).emit(app);
        }
    }
}

/// The language models on offer, the default first: what the "model" option stores for each, and
/// its download size in bytes.
pub fn models() -> Vec<(&'static str, u64)> {
    llm::MODELS.iter().map(|model| (model.id, model.size())).collect()
}

/// Correcting the selection. `PhaseChanged` follows a correction; `ModelChanged` its language model.
pub struct Spelling {
    core: Core,
    shared: Arc<Shared>,
    worker: Worker<Request>,
}

impl Spelling {
    pub fn state(&self) -> Phase {
        self.shared.phase.get()
    }

    pub fn model_status(&self) -> ModelInfo {
        self.shared.model.info()
    }

    /// Shows the language model's folder (or the nearest one that exists) in the file manager.
    pub fn open_model_dir(&self) -> Res<()> {
        crate::platform::reveal(&self.shared.model.existing_dir())?;
        Ok(())
    }

    /// Corrects the selected text, as the shortcut does.
    pub fn fix(&self) -> Res<()> {
        self.worker.send(Request::Fix)
    }

    /// `text` corrected by the chosen engine, without touching the selection: to try it in
    /// Settings. It takes as long as the engine does: call it off the main thread.
    pub fn check(&self, text: &str) -> Res<Correction> {
        let settings = settings::current(&self.core);
        let engine = providers::chosen(&settings, FEATURE).map_err(Error::msg)?;
        engine::correct(&self.shared, &engine, text, engine::Preferences::read(&settings).language).map_err(Error::msg)
    }

    /// Starts downloading the language model in the background; progress arrives as `ModelChanged` events.
    pub fn download_model(&self) -> Res<()> {
        self.shared.model.download(self.core.clone())?;
        Ok(())
    }

    /// Stops a download in progress, or deletes the downloaded language model.
    pub fn delete_model(&self) -> Res<()> {
        self.shared.model.remove(&self.core)?;
        Ok(())
    }
}

/// Whether a shortcut event corrects the selection: each press does.
pub fn fixes_on(kind: ActionKind) -> bool {
    matches!(kind, ActionKind::Press | ActionKind::Tap)
}

fn on_shortcut(app: &Core, action: &popup::Action) {
    if action.command == COMMAND
        && fixes_on(action.kind)
        && let Err(e) = app.state::<Spelling>().and_then(|spelling| spelling.worker.send(Request::Fix))
    {
        eprintln!("island: spelling: {e}");
    }
}

fn spawn(app: Core, shared: Arc<Shared>) -> std::io::Result<Worker<Request>> {
    crate::common::worker::spawn(
        "spelling",
        TICK,
        || (),
        move |(), request| match request {
            Some(Request::Fix) => {
                let phase = engine::fix(&app, &shared, crate::common::selection::raw);
                shared.publish(&app, phase);
            }
            None => {
                shared.model.let_cold_go(KEEP_WARM);
                shared.dictionaries.let_cold_go(KEEP_WARM);
            }
        },
    )
}

pub fn init(core: &Core) -> std::io::Result<Arc<Spelling>> {
    let default_dir = core.paths().data.join("models");
    let emit = |core: &Core, info| ModelChanged(info).emit(core);
    let model = Arc::new(ModelStore::new(FEATURE, llm::MODELS, &settings::current(core), default_dir, emit, llm::load));
    model.preload();
    let shared = Arc::new(Shared { phase: Live::new(Phase::Idle), model, dictionaries: dictionaries::Dictionaries::default() });
    let worker = spawn(core.clone(), Arc::clone(&shared))?;
    let (handle, followed) = (core.clone(), Arc::clone(&shared));
    SettingsChanged::listen_any(core, move |event| followed.model.follow_settings(&handle, &event.0));
    let spelling = core.manage(Spelling { core: core.clone(), shared, worker });
    let handle = core.clone();
    popup::Action::listen_any(core, move |action| on_shortcut(&handle, action));
    Ok(spelling)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Paths, common::delivery::Delivery};

    /// A core of its own under a folder that doesn't exist: no model is downloaded there.
    fn core(settings: serde_json::Value) -> (Core, Shared) {
        let core = Core::new(Paths::under(&std::env::temp_dir().join(format!("ain-spelling-test-{}", std::process::id()))));
        let model = Arc::new(ModelStore::new(FEATURE, llm::MODELS, &settings, core.paths().data.join("models"), |_, _| {}, llm::load));
        (core, Shared { phase: Live::new(Phase::Idle), model, dictionaries: dictionaries::Dictionaries::default() })
    }

    #[test]
    fn each_press_corrects() {
        assert!(fixes_on(ActionKind::Press) && fixes_on(ActionKind::Tap));
        assert!(!fixes_on(ActionKind::Release));
    }

    #[test]
    fn phases_serialize_for_the_page() {
        let done = Phase::Done {
            original: "teh".into(),
            corrected: "the".into(),
            fixes: 1,
            by: Corrector::Dictionaries,
            delivery: Some(Delivery::Typed),
        };
        assert_eq!(
            serde_json::to_value(done).unwrap(),
            json!({ "phase": "done", "original": "teh", "corrected": "the", "fixes": 1, "by": "dictionaries", "delivery": "typed" })
        );
        assert_eq!(serde_json::to_value(Phase::NothingSelected).unwrap(), json!({ "phase": "nothingSelected" }));
    }

    #[test]
    fn offers_its_models_with_their_sizes_the_default_first() {
        assert_eq!(models(), [("qwen2.5-1.5b", 1_117_320_736), ("qwen2.5-0.5b", 491_400_032)]);
    }

    #[test]
    fn the_dictionaries_correct_while_the_model_isnt_downloaded() {
        let (_, shared) = core(json!({}));
        assert!(!shared.model.ready());
        let fixed = engine::correct(&shared, &providers::Engine::Local, "I will recieve teh letter.", None).unwrap();
        assert_eq!(fixed, Correction { text: "I will receive the letter.".into(), fixes: 2, by: Corrector::Dictionaries });
        let long = "a".repeat(MAX_CHARS + 1);
        assert!(engine::correct(&shared, &providers::Engine::Local, &long, None).is_err_and(|e| e.contains("too long")));
    }

    #[test]
    fn the_shortcut_says_when_nothing_is_selected_or_nothing_is_wrong() {
        let (core, shared) = core(json!({}));
        assert_eq!(engine::fix(&core, &shared, || None), Phase::NothingSelected);
        let right = engine::fix(&core, &shared, || Some(" The letter is good. ".into()));
        assert_eq!(
            right,
            Phase::Done {
                original: "The letter is good.".into(),
                corrected: "The letter is good.".into(),
                fixes: 0,
                by: Corrector::Dictionaries,
                delivery: None
            }
        );
        assert_eq!(shared.phase.get(), Phase::Checking, "told while it corrects");
    }

    #[test]
    fn a_correction_to_copy_fails_without_a_clipboard_and_a_removed_provider_is_told() {
        let (core, shared) = core(json!({}));
        let saved = core.paths().config.join("settings.json");
        settings::write(&saved, &json!({ "options": { "spelling": { "apply": "copy" } } })).unwrap();
        settings::init(&core);
        let failed = engine::fix(&core, &shared, || Some("teh letter".into()));
        assert_eq!(failed, Phase::Error { message: "The correction couldn't be copied".into() });
        settings::write(&saved, &json!({ "options": { "spelling": { "engine": "gone" } } })).unwrap();
        let Phase::Error { message } = engine::fix(&core, &shared, || Some("teh letter".into())) else { panic!("an error") };
        assert!(message.contains("gone"), "{message}");
        let _ = std::fs::remove_dir_all(core.paths().config.parent().unwrap());
    }
}
