//! Reads the selected text out loud: the shortcut reads the selection, the tab reads the last text
//! again or stops a reading, the pill follows it. The voice model is chosen, downloaded and stored
//! in Settings, along with its voice; the tab only shows it, and points there until it is ready.

use std::mem::discriminant;

use ain_core::{
    features::{
        ModelInfo, Status,
        tts::{self as backend, Phase},
    },
    popup::Surface,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, StatefulInteractiveElement, Subscription,
    Window,
    component::{Disableable, Sizable, button::Button},
    prelude::FluentBuilder,
};
use serde_json::Value;

use super::{
    dictation::{
        ENGINE, KEEP_LOADED, MODEL_DIR, REMOTE_MODEL, SHOW_PROBLEM_MS, STOP, Speedometer, card, engine_line, head, main_button, now_ms,
        remote_of, status, tab,
    },
    speech_settings::{Capability, Engine, Entry, Menu, Models, ON_THIS_COMPUTER, field, in_window, is_local, panel, section},
};
use crate::{
    app::{self, Ain},
    options::{Field, Kind},
    ui::Look,
    widget::{self, Command, Glance, Mark, Meta, Tone, Widget, mount},
};

/// The voice models on offer, as `(id, name)`; the ids and order match the backend's `MODELS`.
const MODELS: &[(&str, &str)] = &[
    ("kokoro-en", "Kokoro"),
    ("kitten-nano", "Kitten nano"),
    ("piper-en-lessac", "Piper · Lessac"),
    ("piper-fr-siwis", "Piper · Siwis"),
    ("kokoro-fr", "Kokoro · Siwis"),
    ("piper-fr-upmc", "Piper · UPMC"),
    ("piper-fr-tom", "Piper · Tom"),
    ("piper-de-thorsten", "Piper · Thorsten"),
    ("piper-es-davefx", "Piper · Davefx"),
];

/// What a voice model speaks, and what it's good at.
fn about(id: &str) -> &'static str {
    match id {
        "kokoro-en" => "English, 11 voices, the most natural",
        "kitten-nano" => "English, 8 voices, tiny and quick",
        "piper-en-lessac" => "English (US), light and clear",
        "piper-fr-siwis" => "French, light and clear",
        "kokoro-fr" => "French, the most natural; largest download",
        "piper-fr-upmc" => "French, 2 voices",
        "piper-fr-tom" => "French, male voice",
        "piper-de-thorsten" => "German, light and clear",
        "piper-es-davefx" => "Spanish (Spain), light and clear",
        _ => "",
    }
}

/// A model's speakers, in the model's order: the "voice" option is the place of one of them.
/// One-voice models list none.
fn voices(model: &str) -> &'static [&'static str] {
    match model {
        "kokoro-en" => &[
            "Default (US, female)",
            "Bella (US, female)",
            "Nicole (US, female)",
            "Sarah (US, female)",
            "Sky (US, female)",
            "Adam (US, male)",
            "Michael (US, male)",
            "Emma (UK, female)",
            "Isabella (UK, female)",
            "George (UK, male)",
            "Lewis (UK, male)",
        ],
        "kitten-nano" => &[
            "Voice 2 (male)",
            "Voice 2 (female)",
            "Voice 3 (male)",
            "Voice 3 (female)",
            "Voice 4 (male)",
            "Voice 4 (female)",
            "Voice 5 (male)",
            "Voice 5 (female)",
        ],
        "piper-fr-upmc" => &["Jessica (female)", "Pierre (male)"],
        _ => &[],
    }
}

/// What "Try the voice" reads.
const SAMPLE: &str = "Hello! This is how I sound. Select any text and press the shortcut to hear it.";

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    panel_height: Some(176.0),
    options: &[
        // These are drawn by the settings panel, which knows the providers, the downloads and each model's voices.
        ENGINE,
        REMOTE_MODEL,
        Field::new("remoteVoice", "Provider voice", Kind::Text { default: "", placeholder: "", multiline: false }).in_panel(),
        Field::new("model", "Voice model", Kind::Choice { default: MODELS[0].0, choices: MODELS }).in_panel(),
        Field::new("voice", "Voice", Kind::Number { default: 0.0, min: 0.0, max: 63.0, step: 1.0, unit: "", boxed: false }).in_panel(),
        Field::new("speed", "Speed", Kind::Number { default: 1.0, min: 0.5, max: 2.0, step: 0.05, unit: "×", boxed: false }),
        MODEL_DIR,
        KEEP_LOADED,
    ],
    commands: &[Command {
        id: "read",
        label: "Read aloud",
        description: "Reads the selected text out loud; press again to stop.",
        shortcut: Some("Ctrl+Alt+KeyR"),
        surface: Surface::Action,
    }],
    settings_panel: Some(|window, cx| cx.new(|cx| Panel::new(window, cx)).into()),
    ..Meta::new(
        "tts",
        "Read aloud",
        "Text to speech, on this computer or by an AI provider.",
        r#"<path d="M2.75 6.25v3.5h2.5L8.75 12.5v-9L5.25 6.25z"/><path d="M11 5.75a3.25 3.25 0 0 1 0 4.5M12.75 3.75a6 6 0 0 1 0 8.5"/>"#,
        |cx| mount(cx, ReadAloud::new),
    )
};

/// The name of the model with this id, or of the default one.
fn model_name(id: &str) -> &'static str {
    MODELS.iter().find(|(model, _)| *model == id).unwrap_or(&MODELS[0]).1
}

/// Reading or getting ready to: the main button stops it.
pub fn reading(phase: &Phase) -> bool {
    matches!(phase, Phase::Preparing | Phase::Speaking { .. })
}

/// The pill while reading, then briefly what went wrong. `since` is when the phase began.
pub fn tts_glance(phase: &Phase, since: u64, now: u64) -> Option<Glance> {
    let shown = now.saturating_sub(since) < SHOW_PROBLEM_MS;
    match phase {
        Phase::Preparing => Some(Glance { mark: Some(Mark::Eq), wide: true, ..Glance::text("Preparing…") }),
        Phase::Speaking { .. } => Some(Glance { mark: Some(Mark::Eq), wide: true, ..Glance::text("Reading aloud") }),
        Phase::NeedsModel => shown.then(|| Glance { tone: Some(Tone::Alert), wide: true, ..Glance::text("Get a voice first") }),
        Phase::NothingSelected => shown.then(|| Glance { tone: Some(Tone::Muted), ..Glance::text("Select text first") }),
        Phase::Error { .. } => shown.then(|| Glance { tone: Some(Tone::Alert), ..Glance::text("Reading failed") }),
        Phase::Idle => None,
    }
}

/// The line next to the button; `last` is the text read last, "" for none yet.
pub fn status_text(phase: &Phase, last: &str) -> String {
    match phase {
        Phase::Idle if last.is_empty() => "Select text in any app and press the read aloud shortcut (Ctrl+Alt+R) to hear it.".into(),
        Phase::Idle => format!("“{last}”"),
        Phase::NeedsModel => "Choose and download a voice in Settings to start reading.".into(),
        Phase::NothingSelected => "No text is selected. Select some, then press the shortcut again.".into(),
        Phase::Preparing => "Preparing the voice…".into(),
        Phase::Speaking { text } => format!("“{text}”"),
        Phase::Error { message } => message.clone(),
    }
}

pub struct ReadAloud {
    phase: Phase,
    /// When the phase began, in Unix milliseconds.
    since: u64,
    model: ModelInfo,
    /// The text read last: what the main button reads again.
    last: String,
    meter: Speedometer,
    /// The model's download speed, as the card says it.
    speed: String,
}

impl ReadAloud {
    fn new(cx: &mut Context<Self>) -> Self {
        widget::follow::<backend::PhaseChanged, _>(cx, |view, event, cx| {
            view.take(event.0);
            cx.notify();
        });
        widget::follow::<backend::ModelChanged, _>(cx, |view, event, cx| {
            view.take_model(event.0);
            cx.notify();
        });
        let tts = &cx.global::<Ain>().services.tts;
        let mut view = Self {
            phase: Phase::Idle,
            since: 0,
            model: tts.model_status(),
            last: String::new(),
            meter: Speedometer::default(),
            speed: String::new(),
        };
        // A reading already going on is one to read again.
        view.take(tts.state());
        view.since = 0;
        view
    }

    fn take(&mut self, next: Phase) {
        if discriminant(&next) != discriminant(&self.phase) {
            self.since = now_ms();
        }
        if let Phase::Speaking { text } = &next {
            self.last = text.clone();
        }
        self.phase = next;
    }

    fn take_model(&mut self, next: ModelInfo) {
        let received = if let Status::Downloading { received, .. } = next.status { Some(received) } else { None };
        self.speed = self.meter.read(received, now_ms());
        self.model = next;
    }
}

impl Widget for ReadAloud {
    fn glance(&self, now: u64, _: &App) -> Option<Glance> {
        tts_glance(&self.phase, self.since, now)
    }
}

impl Render for ReadAloud {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let remote = remote_of(META.id, cx);
        let busy = reading(&self.phase);
        let enabled = busy || (!self.last.is_empty() && (remote.is_some() || self.model.status == Status::Ready));
        let quote = matches!(self.phase, Phase::Speaking { .. }) || (self.phase == Phase::Idle && !self.last.is_empty());

        let mut main = main_button("read", if busy { STOP } else { META.icon }, busy, enabled, &look);
        if enabled {
            main = main.on_click(cx.listener(|view, _, _, cx| {
                let tts = &cx.global::<Ain>().services.tts;
                let asked = if reading(&view.phase) { tts.control(backend::Command::Stop) } else { tts.speak(view.last.clone()) };
                if let Err(e) = asked {
                    eprintln!("ain: read aloud: {e}");
                }
            }));
        }
        let line = engine_line(remote, model_name(self.model.model), &self.model.status);
        tab(
            head(main, status(status_text(&self.phase, &self.last), quote), None, None, &look),
            Some(card(&line, &self.speed, META.id, &look)),
        )
    }
}

/// A model's speakers as Settings lists them, each by its place in the model.
fn voice_entries(model: &str) -> Vec<Entry> {
    voices(model).iter().enumerate().map(|(at, &name)| Entry::new(at.to_string(), name)).collect()
}

/// The speaker the saved "voice" picks among a model's `count`: the last one when it is past them.
fn voice_shown(saved: f64, count: usize) -> usize {
    (saved.max(0.0) as usize).min(count.saturating_sub(1))
}

/// Read aloud's part of its Settings page: what runs it, and on this computer the voice model with
/// its download and its voice; then a way to hear it.
struct Panel {
    window: AnyWindowHandle,
    engine: Entity<Engine>,
    models: Models,
    /// The chosen model's speakers.
    voices: Menu,
    _settings: Subscription,
}

impl Panel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        widget::follow::<backend::ModelChanged, _>(cx, |panel, event, cx| {
            panel.models.take(event.0);
            in_window(panel.window, cx, Self::sync);
            cx.notify();
        });
        let tts = cx.global::<Ain>().services.tts.clone();
        let info = tts.model_status();
        let mut panel = Self {
            window: window.window_handle(),
            engine: cx.new(|cx| Engine::new(META.id, Capability::Tts, ON_THIS_COMPUTER, window, cx)),
            // Another model has other speakers: it starts on its first.
            models: Models::new("Voice model", MODELS, about, backend::models(), tts, info, window, cx, |_, model, _, cx| {
                let model = model.to_string();
                app::save(cx, |settings| {
                    settings.set_option(META.id, "model", model.into());
                    settings.set_option(META.id, "voice", 0.into());
                });
            }),
            voices: Menu::new(Vec::new(), "", window, cx, |_, voice, _, cx| {
                // A whole number, as the backend reads it.
                let Ok(voice) = voice.parse::<u32>() else { return };
                app::save(cx, |settings| settings.set_option(META.id, "voice", voice.into()));
            }),
            _settings: cx.observe_global_in::<Ain>(window, |panel, window, cx| {
                panel.sync(window, cx);
                cx.notify();
            }),
        };
        panel.sync(window, cx);
        panel
    }

    /// Shows the models and the chosen one's speakers as they are now.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.models.sync(window, cx);
        let entries = voice_entries(self.models.chosen());
        let saved = cx.global::<Ain>().settings.option(META.id, "voice").and_then(Value::as_f64).unwrap_or(0.0);
        let shown = voice_shown(saved, entries.len()).to_string();
        self.voices.show(entries, &shown, window, cx);
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let local = is_local(META.id, cx);
        let mut rows = self.models.rows(cx);
        if !self.voices.is_empty() {
            // Under the model it belongs to, before that model's files.
            rows.insert(1, field("Voice", "", self.voices.render(320.0, "Voice"), cx));
        }
        // On this computer there is nothing to hear until the model is downloaded.
        let sample =
            Button::new("try-voice").label("Try the voice").small().disabled(local && !self.models.ready()).on_click(|_, _, cx| {
                if let Err(e) = cx.global::<Ain>().services.tts.speak(SAMPLE.into()) {
                    eprintln!("ain: read aloud: {e}");
                }
            });
        panel().child(self.engine.clone()).when(local, |panel| panel.child(section("On this computer", rows, cx))).child(section(
            "Preview",
            vec![field("Preview", "Reads a sentence with what is chosen above.", sample, cx)],
            cx,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speaking(text: &str) -> Phase {
        Phase::Speaking { text: text.into() }
    }

    fn error(message: &str) -> Phase {
        Phase::Error { message: message.into() }
    }

    #[test]
    fn the_pill_shows_the_reading_while_it_lasts_and_problems_briefly() {
        assert_eq!(
            tts_glance(&speaking("Hi"), 0, 99_000),
            Some(Glance { mark: Some(Mark::Eq), wide: true, ..Glance::text("Reading aloud") })
        );
        assert_eq!(tts_glance(&Phase::Preparing, 0, 99_000).map(|glance| glance.text), Some("Preparing…".into()));
        assert_eq!(tts_glance(&Phase::NothingSelected, 1000, 2000).map(|glance| glance.text), Some("Select text first".into()));
        assert_eq!(tts_glance(&Phase::NeedsModel, 1000, 2000).and_then(|glance| glance.tone), Some(Tone::Alert));
        assert_eq!(tts_glance(&error("x"), 0, 9000), None);
        assert_eq!(tts_glance(&Phase::Idle, 0, 0), None);
    }

    #[test]
    fn problems_fade_from_the_pill_but_a_failure_shows_while_it_is_fresh() {
        assert_eq!(tts_glance(&Phase::NeedsModel, 1000, 9000), None);
        assert_eq!(tts_glance(&Phase::NothingSelected, 1000, 9000), None);
        assert_eq!(tts_glance(&error("x"), 1000, 2000), Some(Glance { tone: Some(Tone::Alert), ..Glance::text("Reading failed") }));
    }

    #[test]
    fn says_what_is_read_and_what_went_wrong() {
        assert_eq!(status_text(&speaking("Hi"), ""), "“Hi”");
        assert_eq!(status_text(&Phase::Idle, "Hi"), "“Hi”");
        assert_eq!(status_text(&error("No speakers found"), ""), "No speakers found");
        assert!(reading(&Phase::Preparing) && reading(&speaking("Hi")) && !reading(&Phase::Idle));
    }

    #[test]
    fn says_what_to_do_in_each_phase() {
        assert!(status_text(&Phase::Idle, "").contains("Ctrl+Alt+R"));
        assert_eq!(status_text(&Phase::NeedsModel, ""), "Choose and download a voice in Settings to start reading.");
        assert_eq!(status_text(&Phase::NothingSelected, ""), "No text is selected. Select some, then press the shortcut again.");
        assert_eq!(status_text(&Phase::Preparing, ""), "Preparing the voice…");
    }

    #[test]
    fn offers_every_voice_model_of_the_backend_and_says_what_each_is() {
        let ids: Vec<&str> = MODELS.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, backend::models().iter().map(|(id, _)| *id).collect::<Vec<_>>());
        assert!(ids.iter().all(|id| !about(id).is_empty()) && about("gone").is_empty());
        let entries = super::super::speech_settings::model_entries(MODELS, about, &backend::models(), &["kitten-nano"]);
        assert_eq!(
            (entries[0].label.as_ref(), entries[0].detail.as_ref(), entries[0].meta.as_ref(), entries[0].badge.as_ref()),
            ("Kokoro", "English, 11 voices, the most natural", "305 MB", "")
        );
        assert_eq!((entries[1].meta.as_ref(), entries[1].badge.as_ref()), ("25 MB", "Downloaded"));
        assert!(META.settings_panel.is_some());
    }

    #[test]
    fn lists_a_models_speakers_by_their_place_and_none_for_one_voice_models() {
        let said =
            |model| voice_entries(model).into_iter().map(|entry| (entry.value.to_string(), entry.label.to_string())).collect::<Vec<_>>();
        assert_eq!((voices("kokoro-en").len(), voices("kitten-nano").len()), (11, 8));
        assert_eq!(said("piper-fr-upmc"), [("0".to_string(), "Jessica (female)".to_string()), ("1".into(), "Pierre (male)".into())]);
        assert_eq!(said("kitten-nano")[1], ("1".to_string(), "Voice 2 (female)".to_string()));
        assert!(said("piper-fr-siwis").is_empty() && said("gone").is_empty());
        // Every voice fits the "voice" option, and the sample is something to hear.
        let Some(Kind::Number { max, .. }) = META.options.iter().find(|field| field.key == "voice").map(|field| field.kind) else {
            panic!("a number")
        };
        assert!(MODELS.iter().all(|(id, _)| voices(id).len() as f64 <= max + 1.0) && !SAMPLE.is_empty());
    }

    #[test]
    fn shows_the_saved_voice_or_the_last_one_the_model_has() {
        assert_eq!(voice_shown(3.0, 11), 3);
        assert_eq!(voice_shown(10.0, 2), 1, "another model had more voices");
        assert_eq!(voice_shown(-1.0, 2), 0);
        assert_eq!(voice_shown(4.0, 0), 0);
    }

    #[test]
    fn names_the_chosen_voice_model() {
        assert_eq!(model_name("piper-fr-siwis"), "Piper · Siwis");
        assert_eq!(model_name("gone"), "Kokoro");
    }

    #[test]
    fn its_settings_keep_the_model_and_voice_for_the_panel() {
        let field = |key: &str| META.options.iter().find(|field| field.key == key).copied().unwrap();
        assert!(field("model").in_panel && field("voice").in_panel && field("remoteVoice").in_panel && field("engine").in_panel);
        assert!(matches!(field("model").kind, Kind::Choice { default: "kokoro-en", .. }));
        assert!(matches!(field("speed").kind, Kind::Number { default: 1.0, min: 0.5, max: 2.0, .. }) && !field("speed").in_panel);
        assert!(matches!(field("modelDir").kind, Kind::Folder { .. }));
        assert_eq!(field("keepLoaded").kind, Kind::Toggle(false));
    }

    #[test]
    fn binds_its_shortcut_as_an_action_with_no_popup() {
        let [command] = META.commands else { panic!("one command") };
        assert_eq!((command.id, command.shortcut, command.surface), ("read", Some("Ctrl+Alt+KeyR"), Surface::Action));
        assert_eq!((META.glance, META.tab), (true, true));
    }
}
