//! Corrects the selected text, in French or English: the shortcut corrects the selection, the tab
//! shows what changed, the pill follows it. The language model is chosen, downloaded and stored in
//! Settings, where a correction can be tried; until it is there, the built-in dictionaries correct.

use std::mem::discriminant;

use ain_core::{
    Res,
    features::{
        ModelInfo, Status,
        spelling::{self as backend, Correction, Corrector, Delivery, Phase, Spelling as Backend},
    },
    popup::Surface,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Window,
    component::{
        Sizable,
        button::Button,
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
    px,
};

use super::{
    dictation::{ENGINE, KEEP_LOADED, MODEL_DIR, REMOTE_MODEL, SHOW_PROBLEM_MS, Speedometer, card, engine_line, now_ms, remote_of, status},
    speech_settings::{Capability, Engine, ModelFiles, Models, Own, field, in_window, is_local, note, panel, section},
};
use crate::{
    app::{self, Ain},
    options::{Field, Kind},
    ui::Look,
    widget::{self, Command, Glance, Mark, Meta, Tone, Widget, mount},
};

/// The language models on offer, as `(id, name)`; the ids and order match the backend's `MODELS`.
const MODELS: &[(&str, &str)] = &[("qwen2.5-1.5b", "Qwen2.5 1.5B"), ("qwen2.5-0.5b", "Qwen2.5 0.5B")];

/// What a language model is good at.
fn about(id: &str) -> &'static str {
    match id {
        "qwen2.5-1.5b" => "Spelling and grammar, French and English; the most accurate",
        "qwen2.5-0.5b" => "Lighter and quicker, less accurate",
        _ => "",
    }
}

/// The dictionaries built into the app, as the island names them.
const DICTIONARIES: &str = "Dictionaries · French & English";

/// Spelling's own engine: the language model, with the dictionaries as its fallback.
const OWN_ENGINE: Own = Own {
    label: "On this computer",
    detail: "The language model below, or the built-in dictionaries when it can't; nothing leaves the computer",
};

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    panel_height: Some(200.0),
    options: &[
        // Drawn by the settings panel, which knows the providers and the downloads.
        ENGINE,
        REMOTE_MODEL,
        Field::new("model", "Language model", Kind::Choice { default: MODELS[0].0, choices: MODELS }).in_panel(),
        Field::new(
            "language",
            "Language",
            Kind::Choice { default: "auto", choices: &[("auto", "Detect"), ("fr", "French"), ("en", "English")] },
        ),
        Field::new(
            "apply",
            "Correction",
            Kind::Choice { default: "replace", choices: &[("replace", "Replace the selection"), ("copy", "Copy it")] },
        )
        .hint("Replacing types the corrected text over the selection; where typing isn't allowed, it is copied."),
        MODEL_DIR,
        KEEP_LOADED,
    ],
    commands: &[Command {
        id: "fix",
        label: "Correct spelling",
        description: "Corrects the selected text in French or English.",
        shortcut: Some("Ctrl+Alt+KeyO"),
        surface: Surface::Action,
    }],
    settings_panel: Some(|window, cx| cx.new(|cx| Panel::new(window, cx)).into()),
    ..Meta::new(
        "spelling",
        "Spelling",
        "Corrects the selected text, in French or English, on this computer or by an AI provider.",
        r#"<path d="M2.5 11.5 5 4.5l2.5 7M3.4 9h3.2"/><path d="m8.5 9.75 2 2 3.5-4.5"/>"#,
        |cx| mount(cx, Spelling::new),
    )
};

/// How long a result stays on the pill.
const SHOW_DONE_MS: u64 = 2500;
/// What the box to try a correction in shows while empty.
const SAMPLE: &str = "Je vais a l'ecole demain. I recieve teh letter.";

/// The name of the model with this id, or of the default one.
fn model_name(id: &str) -> &'static str {
    MODELS.iter().find(|(model, _)| *model == id).unwrap_or(&MODELS[0]).1
}

/// "1 fix", "3 fixes".
pub fn fixes(n: u32) -> String {
    format!("{n} {}", if n == 1 { "fix" } else { "fixes" })
}

/// Who corrected, when it was the fallback: the dictionaries.
fn by_line(by: Corrector) -> &'static str {
    if by == Corrector::Dictionaries { " by the dictionaries" } else { "" }
}

/// The pill while correcting, then briefly how it went. `since` is when the phase began.
pub fn spelling_glance(phase: &Phase, since: u64, now: u64) -> Option<Glance> {
    let age = now.saturating_sub(since);
    let muted = |text: String| Glance { tone: Some(Tone::Muted), ..Glance::text(text) };
    match phase {
        Phase::Checking => Some(Glance { mark: Some(Mark::Eq), wide: true, ..Glance::text("Correcting…") }),
        Phase::Done { .. } if age >= SHOW_DONE_MS => None,
        Phase::Done { delivery: None, .. } => Some(muted("No mistakes".into())),
        Phase::Done { fixes: n, delivery: Some(Delivery::Copied), .. } => Some(muted(format!("{} · copied", fixes(*n)))),
        Phase::Done { fixes: n, .. } => Some(muted(fixes(*n))),
        Phase::NothingSelected => (age < SHOW_PROBLEM_MS).then(|| muted("Select text first".into())),
        Phase::Error { .. } => (age < SHOW_PROBLEM_MS).then(|| Glance { tone: Some(Tone::Alert), ..Glance::text("Correction failed") }),
        Phase::Idle => None,
    }
}

/// The line in the island's tab.
pub fn status_text(phase: &Phase) -> String {
    match phase {
        Phase::Idle => "Select text in any app and press the spelling shortcut (Ctrl+Alt+O) to correct it.".into(),
        Phase::NothingSelected => "No text is selected. Select some, then press the shortcut again.".into(),
        Phase::Checking => "Correcting…".into(),
        Phase::Done { delivery: None, by, .. } => format!("No mistakes found{}.", by_line(*by)),
        Phase::Done { fixes: n, by, delivery: Some(Delivery::Copied), .. } => {
            format!("{}{}, copied: paste it where you want it.", fixes(*n), by_line(*by))
        }
        Phase::Done { fixes: n, by, .. } => format!("{}{}, typed over the selection.", fixes(*n), by_line(*by)),
        Phase::Error { message } => message.clone(),
    }
}

/// What the island's card shows on this computer: the model, or the built-in dictionaries
/// standing in for it (they need nothing downloaded: ready).
fn local_card(model: &ModelInfo) -> (&'static str, Status) {
    match model.status {
        Status::Ready | Status::Downloading { .. } => (model_name(model.model), model.status.clone()),
        Status::Missing { .. } | Status::Error { .. } => (DICTIONARIES, Status::Ready),
    }
}

/// What Settings says of a correction that was tried there, or of why it couldn't be.
fn tried(result: &Result<Correction, String>) -> String {
    match result {
        Ok(correction) if correction.fixes > 0 => format!("{} ({}{})", correction.text, fixes(correction.fixes), by_line(correction.by)),
        Ok(correction) => format!("No mistakes found{}.", by_line(correction.by)),
        Err(message) => message.clone(),
    }
}

impl ModelFiles for Backend {
    fn download(&self) -> Res<()> {
        self.download_model()
    }

    fn remove(&self) -> Res<()> {
        self.delete_model()
    }

    fn open_folder(&self) -> Res<()> {
        self.open_model_dir()
    }
}

pub struct Spelling {
    phase: Phase,
    /// When the phase began, in Unix milliseconds.
    since: u64,
    model: ModelInfo,
    meter: Speedometer,
    /// The model's download speed, as the card says it.
    speed: String,
}

impl Spelling {
    fn new(cx: &mut Context<Self>) -> Self {
        widget::follow::<backend::PhaseChanged, _>(cx, |view, event, cx| {
            view.take(event.0);
            cx.notify();
        });
        widget::follow::<backend::ModelChanged, _>(cx, |view, event, cx| {
            view.take_model(event.0);
            cx.notify();
        });
        let spelling = &cx.global::<Ain>().services.spelling;
        Self { phase: spelling.state(), since: 0, model: spelling.model_status(), meter: Speedometer::default(), speed: String::new() }
    }

    fn take(&mut self, next: Phase) {
        if discriminant(&next) != discriminant(&self.phase) {
            self.since = now_ms();
        }
        self.phase = next;
    }

    fn take_model(&mut self, next: ModelInfo) {
        let received = if let Status::Downloading { received, .. } = next.status { Some(received) } else { None };
        self.speed = self.meter.read(received, now_ms());
        self.model = next;
    }
}

impl Widget for Spelling {
    fn glance(&self, now: u64, _: &App) -> Option<Glance> {
        spelling_glance(&self.phase, self.since, now)
    }
}

impl Render for Spelling {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        // What was corrected, and into what; nothing when the text was right.
        let shown = match &self.phase {
            Phase::Done { original, corrected, delivery: Some(_), .. } => Some((format!("“{original}”"), format!("“{corrected}”"))),
            _ => None,
        };
        let (before, after) = shown.unzip();
        let now = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(status(status_text(&self.phase), false))
            .children(before.map(|before| status(before, true).text_color(look.muted)))
            .children(after.map(|after| status(after, true)));
        let (name, state) = local_card(&self.model);
        let line = engine_line(remote_of(META.id, cx), name, &state);
        div().flex().flex_col().gap(px(12.0)).child(now).child(card(&line, &self.speed, META.id, &look))
    }
}

/// Spelling's part of its Settings page: what runs it, on this computer the language model with
/// its download, then a way to try a correction.
struct Panel {
    window: AnyWindowHandle,
    engine: Entity<Engine>,
    models: Models,
    /// The text to try a correction on.
    sample: Entity<InputState>,
    /// How the last correction tried went; "" before any.
    result: String,
    _settings: Subscription,
    _typed: Subscription,
}

impl Panel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        widget::follow::<backend::ModelChanged, _>(cx, |panel, event, cx| {
            panel.models.take(event.0);
            in_window(panel.window, cx, Self::sync);
            cx.notify();
        });
        let spelling = cx.global::<Ain>().services.spelling.clone();
        let info = spelling.model_status();
        let sample = cx.new(|cx| InputState::new(window, cx).placeholder(SAMPLE));
        Self {
            window: window.window_handle(),
            engine: cx.new(|cx| Engine::new(META.id, Capability::Text, OWN_ENGINE, window, cx)),
            models: Models::new("Language model", MODELS, about, backend::models(), spelling, info, window, cx, |_, model, _, cx| {
                let model = model.to_string();
                app::save(cx, |settings| settings.set_option(META.id, "model", model.into()));
            }),
            _typed: cx.subscribe(&sample, |panel, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    panel.try_it(cx);
                }
            }),
            sample,
            result: String::new(),
            _settings: cx.observe_global_in::<Ain>(window, |panel, window, cx| {
                panel.sync(window, cx);
                cx.notify();
            }),
        }
    }

    /// Shows the models as they are now.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.models.sync(window, cx);
    }

    /// Corrects the text in the box with the chosen engine, off the main thread: a model takes a while.
    fn try_it(&mut self, cx: &mut Context<Self>) {
        let text = self.sample.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.result = "Correcting…".into();
        cx.notify();
        let spelling = cx.global::<Ain>().services.spelling.clone();
        let checking = cx.background_spawn(async move { spelling.check(&text).map_err(|e| e.to_string()) });
        cx.spawn(async move |panel, cx| {
            let result = checking.await;
            _ = panel.update(cx, |panel, cx| {
                panel.result = tried(&result);
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let correct = Button::new("try-spelling").label("Correct").small().on_click(cx.listener(|panel, _, _, cx| panel.try_it(cx)));
        let control = h_flex().items_center().gap_2().child(div().w(px(280.0)).child(Input::new(&self.sample))).child(correct);
        let result = SharedString::from(self.result.clone());
        let try_it = v_flex()
            .child(field("Try it", "Corrects a sentence with what is chosen above, leaving the selection alone.", control, cx))
            .when(!result.is_empty(), |row| row.child(div().px_4().pb_3().child(note(result, cx))))
            .into_any_element();
        panel()
            .child(self.engine.clone())
            .when(is_local(META.id, cx), |panel| panel.child(section("On this computer", self.models.rows(cx), cx)))
            .child(section("Try it", vec![try_it], cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(fixes: u32, delivery: Option<Delivery>, by: Corrector) -> Phase {
        Phase::Done { original: "teh cat".into(), corrected: "the cat".into(), fixes, by, delivery }
    }

    fn typed(fixes: u32) -> Phase {
        done(fixes, Some(Delivery::Typed), Corrector::Model)
    }

    fn error(message: &str) -> Phase {
        Phase::Error { message: message.into() }
    }

    fn info(status: Status) -> ModelInfo {
        ModelInfo { model: "qwen2.5-1.5b", dir: "D:/Models/qwen2.5-1.5b-instruct-q4_k_m".into(), installed: Vec::new(), status }
    }

    #[test]
    fn the_pill_shows_the_correction_while_it_runs_then_how_it_went_briefly() {
        let muted = |text: &'static str| Some(Glance { tone: Some(Tone::Muted), ..Glance::text(text) });
        assert_eq!(
            spelling_glance(&Phase::Checking, 0, 99_000),
            Some(Glance { mark: Some(Mark::Eq), wide: true, ..Glance::text("Correcting…") })
        );
        assert_eq!(spelling_glance(&typed(1), 1000, 2000), muted("1 fix"));
        assert_eq!(spelling_glance(&done(3, Some(Delivery::Copied), Corrector::Model), 1000, 2000), muted("3 fixes · copied"));
        assert_eq!(spelling_glance(&done(0, None, Corrector::Model), 1000, 2000), muted("No mistakes"));
        assert_eq!(spelling_glance(&typed(1), 0, 9000), None);
        assert_eq!(spelling_glance(&Phase::Idle, 0, 0), None);
    }

    #[test]
    fn the_pill_shows_problems_while_they_are_fresh() {
        assert_eq!(
            spelling_glance(&Phase::NothingSelected, 1000, 2000),
            Some(Glance { tone: Some(Tone::Muted), ..Glance::text("Select text first") })
        );
        assert_eq!(spelling_glance(&error("x"), 1000, 2000), Some(Glance { tone: Some(Tone::Alert), ..Glance::text("Correction failed") }));
        assert_eq!(spelling_glance(&Phase::NothingSelected, 1000, 9000), None);
        assert_eq!(spelling_glance(&error("x"), 1000, 9000), None);
    }

    #[test]
    fn says_what_to_do_in_each_phase() {
        assert!(status_text(&Phase::Idle).contains("Ctrl+Alt+O"));
        assert!(status_text(&Phase::NothingSelected).contains("No text is selected"));
        assert_eq!(status_text(&Phase::Checking), "Correcting…");
        assert_eq!(status_text(&typed(2)), "2 fixes, typed over the selection.");
        assert_eq!(status_text(&done(1, Some(Delivery::Copied), Corrector::Model)), "1 fix, copied: paste it where you want it.");
        assert_eq!(status_text(&done(0, None, Corrector::Model)), "No mistakes found.");
        assert_eq!(
            status_text(&done(1, Some(Delivery::Typed), Corrector::Dictionaries)),
            "1 fix by the dictionaries, typed over the selection."
        );
        assert_eq!(status_text(&done(0, None, Corrector::Dictionaries)), "No mistakes found by the dictionaries.");
        assert_eq!(status_text(&error("The provider answered 500")), "The provider answered 500");
        assert_eq!((fixes(1), fixes(0)), ("1 fix".to_string(), "0 fixes".to_string()));
    }

    #[test]
    fn binds_its_shortcut_as_an_action_with_no_popup() {
        let [command] = META.commands else { panic!("one command") };
        assert_eq!(
            (command.id, command.label, command.shortcut, command.surface),
            ("fix", "Correct spelling", Some("Ctrl+Alt+KeyO"), Surface::Action)
        );
        assert_eq!((META.glance, META.tab), (true, true));
    }

    #[test]
    fn a_new_phase_starts_its_clock() {
        let mut view =
            Spelling { phase: Phase::Idle, since: 0, model: info(Status::Ready), meter: Speedometer::default(), speed: String::new() };
        view.take(typed(1));
        assert!(view.since > 0);
        assert_eq!(view.glance_text(), Some("1 fix".to_string()));
        view.take_model(info(Status::Downloading { received: 1, total: 2 }));
        assert_eq!((view.model.status.clone(), view.speed.as_str()), (Status::Downloading { received: 1, total: 2 }, ""));
    }

    impl Spelling {
        /// What the pill says right now.
        fn glance_text(&self) -> Option<String> {
            spelling_glance(&self.phase, self.since, now_ms()).map(|glance| glance.text.to_string())
        }
    }

    #[test]
    fn the_card_names_the_model_the_dictionaries_standing_in_for_it_or_the_providers_model() {
        let missing = info(Status::Missing { size: 1_120_000_000 });
        assert_eq!(local_card(&missing), (DICTIONARIES, Status::Ready));
        assert_eq!(local_card(&info(Status::Error { message: "network".into() })), (DICTIONARIES, Status::Ready));
        assert_eq!(local_card(&info(Status::Ready)), ("Qwen2.5 1.5B", Status::Ready));
        let halfway = Status::Downloading { received: 1, total: 2 };
        assert_eq!(local_card(&info(halfway.clone())), ("Qwen2.5 1.5B", halfway));
        // A provider's model needs nothing downloaded, whatever the model here.
        let (name, state) = local_card(&missing);
        let remote = engine_line(Some("Lab · gpt-4.1-mini".into()), name, &state);
        assert_eq!((remote.title.as_str(), remote.detail.as_str()), ("Lab · gpt-4.1-mini", "Ready"));
        assert_eq!(engine_line(None, name, &state).title, DICTIONARIES);
    }

    #[test]
    fn says_how_a_correction_tried_in_settings_went() {
        let by = |text: &str, fixes, by| Ok(Correction { text: text.into(), fixes, by });
        assert_eq!(tried(&by("the cat", 1, Corrector::Model)), "the cat (1 fix)");
        assert_eq!(tried(&by("fine", 0, Corrector::Model)), "No mistakes found.");
        assert_eq!(tried(&by("the cat", 1, Corrector::Dictionaries)), "the cat (1 fix by the dictionaries)");
        assert_eq!(tried(&by("fine", 0, Corrector::Dictionaries)), "No mistakes found by the dictionaries.");
        assert_eq!(tried(&by("the cat", 2, Corrector::Provider)), "the cat (2 fixes)");
        assert_eq!(tried(&Err("The text is too long".into())), "The text is too long");
    }

    #[test]
    fn its_settings_leave_the_engine_and_model_to_the_panel_the_rest_as_standard_controls() {
        let field = |key: &str| META.options.iter().find(|field| field.key == key).copied().unwrap();
        assert!(field("engine").in_panel && field("remoteModel").in_panel && field("model").in_panel);
        assert!(matches!(field("model").kind, Kind::Choice { default: "qwen2.5-1.5b", .. }));
        assert!(matches!(field("language").kind, Kind::Choice { default: "auto", .. }) && !field("language").in_panel);
        assert!(matches!(field("apply").kind, Kind::Choice { default: "replace", .. }) && !field("apply").hint.is_empty());
        assert!(matches!(field("modelDir").kind, Kind::Folder { .. }));
        assert_eq!(field("keepLoaded").kind, Kind::Toggle(false));
        assert!(META.settings_panel.is_some() && OWN_ENGINE.detail.contains("dictionaries"));
    }

    #[test]
    fn offers_every_language_model_of_the_backend_and_says_which_are_downloaded() {
        let ids: Vec<&str> = MODELS.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, backend::models().iter().map(|(id, _)| *id).collect::<Vec<_>>());
        assert!(ids.iter().all(|id| !about(id).is_empty()) && about("gone").is_empty());
        let entries = super::super::speech_settings::model_entries(MODELS, about, &backend::models(), &["qwen2.5-0.5b"]);
        assert_eq!((entries[0].label.as_ref(), entries[0].meta.as_ref(), entries[0].badge.as_ref()), ("Qwen2.5 1.5B", "1.1 GB", ""));
        assert_eq!((entries[1].meta.as_ref(), entries[1].badge.as_ref()), ("491 MB", "Downloaded"));
        assert_eq!((model_name("qwen2.5-0.5b"), model_name("gone")), ("Qwen2.5 0.5B", "Qwen2.5 1.5B"));
        assert!(!SAMPLE.is_empty());
    }
}
