//! A spoken conversation with PersonaPlex: the shortcut or the tab's button starts and ends it, the
//! pill says who is speaking, and the tab shows the voice's last words. Where it runs (this
//! computer, where the app installs it, or an AI provider's server), the voice and the persona are
//! set in Settings.

use std::mem::discriminant;

use ain_core::{
    Res,
    features::persona::{self as backend, DEFAULT_PROMPT, LocalInfo, Persona, Phase, Setup, Weights},
    popup::Surface,
};
use gpui_kit::{
    App, AppContext, Context, Entity, Hsla, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window,
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
};

use super::{
    dictation::{
        CardLine, CardState, ENGINE, REMOTE_MODEL, SHOW_PROBLEM_MS, STOP, Speedometer, card, chip, downloading, head, main_button, now_ms,
        open_settings, progress_of, status, tab,
    },
    speech_settings::{Capability, Engine, Own, caption, is_local, note, panel, progress_bar, section},
};
use crate::{
    app::Ain,
    options::{Field, Kind},
    ui::Look,
    widget::{self, Command, Glance, Mark, Meta, Tone, Widget, mount},
};

/// PersonaPlex's voices, as `(id, name)`; the ids and order match the backend's `VOICES`.
const VOICES: &[(&str, &str)] = &[
    ("NATF0", "Natural, female 1"),
    ("NATF1", "Natural, female 2"),
    ("NATF2", "Natural, female 3"),
    ("NATF3", "Natural, female 4"),
    ("NATM0", "Natural, male 1"),
    ("NATM1", "Natural, male 2"),
    ("NATM2", "Natural, male 3"),
    ("NATM3", "Natural, male 4"),
    ("VARF0", "Varied, female 1"),
    ("VARF1", "Varied, female 2"),
    ("VARF2", "Varied, female 3"),
    ("VARF3", "Varied, female 4"),
    ("VARF4", "Varied, female 5"),
    ("VARM0", "Varied, male 1"),
    ("VARM1", "Varied, male 2"),
    ("VARM2", "Varied, male 3"),
    ("VARM3", "Varied, male 4"),
    ("VARM4", "Varied, male 5"),
];

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    panel_height: Some(200.0),
    options: &[
        // Drawn by the settings panel: this computer, or an AI provider whose server and token it uses.
        ENGINE,
        REMOTE_MODEL,
        Field::new("voice", "Voice", Kind::Choice { default: "NATF2", choices: VOICES }),
        Field::new("prompt", "Persona", Kind::Text { default: DEFAULT_PROMPT, placeholder: "", multiline: true }).hint(
            "Who it plays: its role, its manner, what it knows. Taken at the start of each conversation; it uses dictation's microphone.",
        ),
        Field::new("hfToken", "Hugging Face token", Kind::Secret { placeholder: "hf_…" }).hint(
            "For PersonaPlex on this computer: its weights download once you accept their license on huggingface.co/nvidia/personaplex-7b-v1.",
        ),
        Field::new("cpuOffload", "Offload to the CPU", Kind::Toggle(false)).hint(
            "PersonaPlex's own way to run on a GPU short of 24 GB, with part of the model in RAM. It doesn't work yet (PersonaPlex stops at its first step), and would be too slow to talk live anyway.",
        ),
        Field::new("modelDir", "Model folder", Kind::Folder { placeholder: "Default folder" })
            .hint("Where PersonaPlex on this computer is installed, with its weights."),
    ],
    commands: &[Command {
        id: "talk",
        label: "Talk",
        description: "Starts a conversation with PersonaPlex; press again to end it.",
        shortcut: Some("Ctrl+Alt+KeyT"),
        surface: Surface::Action,
    }],
    settings_panel: Some(|window, cx| cx.new(|cx| Panel::new(window, cx)).into()),
    ..Meta::new(
        "persona",
        "Conversation",
        "Talk with NVIDIA PersonaPlex, both at once, like on a call.",
        r#"<path d="M2.75 4.25a1.5 1.5 0 0 1 1.5-1.5h7.5a1.5 1.5 0 0 1 1.5 1.5v5a1.5 1.5 0 0 1-1.5 1.5H7l-3 2.5v-2.5h0a1.25 1.25 0 0 1-1.25-1.25z"/><path d="M5.75 6v1.25M8 5.25v2.75M10.25 6v1.25"/>"#,
        |cx| mount(cx, Conversation::new),
    )
};

/// Starting, connecting or talking: the main button ends it.
pub fn talking(phase: &Phase) -> bool {
    matches!(phase, Phase::Starting { .. } | Phase::Connecting | Phase::Live { .. })
}

/// The pill while talking: who speaks, and how loud the user is; then briefly what went wrong.
/// `since` is when the phase began.
pub fn persona_glance(phase: &Phase, since: u64, now: u64) -> Option<Glance> {
    let busy = |text: &'static str| Some(Glance { mark: Some(Mark::Eq), wide: true, ..Glance::text(text) });
    match phase {
        Phase::Starting { .. } => busy("Starting…"),
        Phase::Connecting => busy("Connecting…"),
        Phase::Live { speaking: true, .. } => busy("Speaking"),
        Phase::Live { level, .. } => Some(Glance { mark: Some(Mark::Mic), level: Some(*level), wide: true, ..Glance::text("Listening") }),
        Phase::Error { .. } => {
            (now.saturating_sub(since) < SHOW_PROBLEM_MS).then(|| Glance { tone: Some(Tone::Alert), ..Glance::text("Conversation failed") })
        }
        Phase::Idle => None,
    }
}

/// The line next to the button.
pub fn status_text(phase: &Phase) -> String {
    match phase {
        Phase::Idle => "Press the talk shortcut (Ctrl+Alt+T) and speak with PersonaPlex. It listens while it speaks: interrupt it anytime. Wear headphones so it doesn't hear itself.".into(),
        Phase::Starting { line } => format!("Starting PersonaPlex… {line}").trim().to_string(),
        Phase::Connecting => "Connecting to PersonaPlex…".into(),
        Phase::Live { said, .. } if said.is_empty() => "Listening… say hello.".into(),
        Phase::Live { said, .. } => format!("“{said}”"),
        Phase::Error { message } => message.clone(),
    }
}

/// The tab's card while PersonaPlex on this computer isn't ready to talk: what it lacks, and how
/// far its install or download is; `None` once ready.
fn local_line(info: &LocalInfo) -> Option<CardLine> {
    let line = |detail: String, state| CardLine { title: "PersonaPlex".into(), detail, progress: None, state, received: None };
    match &info.setup {
        Setup::Missing => return Some(line("Not installed".into(), CardState::Missing)),
        Setup::Installing { .. } => return Some(line("Installing…".into(), CardState::Downloading)),
        Setup::Error { message } => return Some(line(format!("Install failed: {message}"), CardState::Error)),
        Setup::Ready => {}
    }
    match &info.model {
        Weights::Missing => Some(line("Model not downloaded yet".into(), CardState::Missing)),
        Weights::Downloading { received, total } => Some(CardLine {
            progress: Some(progress_of(*received, *total)),
            received: Some(*received),
            ..line(downloading(*received, *total), CardState::Downloading)
        }),
        Weights::Error { message } => Some(line(format!("Download failed: {message}"), CardState::Error)),
        Weights::Ready => None,
    }
}

pub struct Conversation {
    phase: Phase,
    /// When the phase began, in Unix milliseconds.
    since: u64,
    /// PersonaPlex on this computer; unknown until the backend has looked.
    local: Option<LocalInfo>,
    meter: Speedometer,
    /// The weights' download speed, as the card says it.
    speed: String,
}

impl Conversation {
    fn new(cx: &mut Context<Self>) -> Self {
        widget::follow::<backend::PhaseChanged, _>(cx, |view, event, cx| {
            view.take(event.0);
            cx.notify();
        });
        // The backend says again when the settings change, e.g. another models folder.
        widget::follow::<backend::LocalChanged, _>(cx, |view, event, cx| {
            view.take_local(event.0);
            cx.notify();
        });
        let persona = cx.global::<Ain>().services.persona.clone();
        let phase = persona.state();
        // Where PersonaPlex stands is read from the disk: off the main thread.
        cx.spawn(async move |view, cx| {
            let info = cx.background_spawn(async move { persona.local_status() }).await;
            _ = view.update(cx, |view, cx| {
                // Unless the backend said something newer meanwhile.
                if view.local.is_none() {
                    view.take_local(info);
                    cx.notify();
                }
            });
        })
        .detach();
        Self { phase, since: 0, local: None, meter: Speedometer::default(), speed: String::new() }
    }

    fn take(&mut self, next: Phase) {
        if discriminant(&next) != discriminant(&self.phase) {
            self.since = now_ms();
        }
        self.phase = next;
    }

    fn take_local(&mut self, next: LocalInfo) {
        let received = if let Weights::Downloading { received, .. } = next.model { Some(received) } else { None };
        self.speed = self.meter.read(received.filter(|_| next.setup == Setup::Ready), now_ms());
        self.local = Some(next);
    }
}

impl Widget for Conversation {
    fn glance(&self, now: u64, _: &App) -> Option<Glance> {
        persona_glance(&self.phase, self.since, now)
    }
}

impl Render for Conversation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let busy = talking(&self.phase);
        let level = if let Phase::Live { level, .. } = self.phase { Some(level) } else { None };
        let quote = matches!(&self.phase, Phase::Live { said, .. } if !said.is_empty());
        // An AI provider's server talks instead: nothing of this computer's PersonaPlex to show.
        let here = cx.global::<Ain>().settings.text(META.id, "engine").unwrap_or("").is_empty();

        let main = main_button("talk", if busy { STOP } else { META.icon }, busy, true, &look).on_click(cx.listener(|_, _, _, cx| {
            if let Err(e) = cx.global::<Ain>().services.persona.control(backend::Command::Toggle) {
                eprintln!("ain: conversation: {e}");
            }
        }));
        let settings = (!busy).then(|| chip("settings", "Settings", false, &look).on_click(|_, _, cx| open_settings(META.id, cx)));
        // PersonaPlex on this computer, read-only, until it is installed and downloaded: Settings does both.
        let line = self.local.as_ref().filter(|_| here).and_then(local_line);
        tab(
            head(main, status(status_text(&self.phase), quote), level, settings, &look),
            line.map(|line| card(&line, &self.speed, META.id, &look)),
        )
    }
}

/// The feature's own engine: PersonaPlex, installed and run on this computer by the app.
const THIS_COMPUTER: Own = Own { label: "On this computer", detail: "PersonaPlex, run by the app; it needs an NVIDIA GPU with 24 GB" };

/// How the steps of the install name themselves, as the backend words them.
const STEPS: [&str; 5] = ["Getting ready", "Making its Python environment", "Installing PyTorch", "Installing PersonaPlex", "No uv here"];

/// What the button beside PersonaPlex's state does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LocalAction {
    Install,
    /// Stops an install, or deletes what is installed.
    Remove,
}

/// What Settings says about PersonaPlex on this computer, and what its button does there.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LocalSetup {
    detail: String,
    action: LocalAction,
    label: &'static str,
}

fn local_setup(info: &LocalInfo) -> LocalSetup {
    let setup = |detail: String, action, label| LocalSetup { detail, action, label };
    match &info.setup {
        Setup::Missing => setup(
            "Not installed. Installing takes about 5 GB (Python and PyTorch, with uv, or pip without it); then download the model, about 17 GB."
                .into(),
            LocalAction::Install,
            "Install",
        ),
        // The install's own words ("Installing PyTorch… 3:07") stand alone; uv's and pip's follow "Installing…".
        Setup::Installing { line } if STEPS.iter().any(|step| line.starts_with(step)) => setup(line.clone(), LocalAction::Remove, "Cancel"),
        Setup::Installing { line } => setup(format!("Installing… {line}").trim().to_string(), LocalAction::Remove, "Cancel"),
        Setup::Ready if info.running => setup("Installed, running now".into(), LocalAction::Remove, "Remove"),
        Setup::Ready => {
            setup("Installed. It starts with a conversation, and stops after 10 minutes unused.".into(), LocalAction::Remove, "Remove")
        }
        Setup::Error { message } => setup(format!("Install failed: {message}"), LocalAction::Install, "Retry"),
    }
}

/// What the button for the model's weights does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WeightsAction {
    Download,
    Stop,
}

#[derive(Debug, Clone, PartialEq)]
struct WeightsSetup {
    detail: String,
    action: WeightsAction,
    label: &'static str,
    /// How far the download is (0–1); none when nothing downloads.
    progress: Option<f32>,
}

/// Once installed, what Settings says about the model's weights while they are not all there, and
/// what their button does; `None` before, and once they are downloaded.
fn weights_setup(info: &LocalInfo) -> Option<WeightsSetup> {
    if info.setup != Setup::Ready {
        return None;
    }
    let setup = |detail: String, action, label| WeightsSetup { detail, action, label, progress: None };
    match &info.model {
        Weights::Missing => Some(setup(
            "Installed. Its model isn't downloaded yet; it needs your Hugging Face token.".into(),
            WeightsAction::Download,
            "Download · 17 GB",
        )),
        Weights::Downloading { received, total } => Some(WeightsSetup {
            progress: Some(progress_of(*received, *total)),
            ..setup(downloading(*received, *total), WeightsAction::Stop, "Stop")
        }),
        Weights::Ready => None,
        Weights::Error { message } => Some(setup(format!("Download failed: {message}"), WeightsAction::Download, "Retry")),
    }
}

/// Whether there is something to test: once installed, unless the model is on its way (a test
/// would fetch it too); and a test going on can always be stopped.
fn offers_test(info: &LocalInfo, testing: bool) -> bool {
    testing || (info.setup == Setup::Ready && !matches!(info.model, Weights::Downloading { .. }))
}

/// How a test start of the server stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Test {
    Busy(String),
    Passed(String),
    Failed(String),
}

/// A test while the server starts: its last line of output.
fn test_progress(line: &str) -> Test {
    Test::Busy(format!("Starting PersonaPlex… {line}").trim().to_string())
}

/// How a test ended: the port the server answered on, that it was stopped, or why it didn't start.
fn test_outcome(outcome: Result<u16, String>) -> Test {
    match outcome {
        Ok(port) => Test::Passed(format!("Running: PersonaPlex answered on port {port}. It stops after 10 minutes unused.")),
        Err(why) if why == "cancelled" => Test::Failed("Test stopped.".into()),
        Err(why) => Test::Failed(format!("It didn't start: {why}")),
    }
}

/// The conversation's part of its Settings page: what runs it, and PersonaPlex on this computer,
/// to install, download, test and remove.
struct Panel {
    engine: Entity<Engine>,
    /// PersonaPlex on this computer; unknown until the backend has looked.
    local: Option<LocalInfo>,
    meter: Speedometer,
    /// The weights' download speed, as the card says it.
    speed: String,
    /// A test start is going on.
    testing: bool,
    test: Option<Test>,
    /// Why the last thing asked couldn't be done.
    problem: Option<String>,
}

impl Panel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        widget::follow::<backend::LocalChanged, _>(cx, |panel, event, cx| {
            panel.take_local(event.0);
            cx.notify();
        });
        widget::follow::<backend::TestProgress, _>(cx, |panel, event, cx| {
            if panel.testing {
                panel.test = Some(test_progress(&event.0));
                cx.notify();
            }
        });
        let persona = cx.global::<Ain>().services.persona.clone();
        // Where PersonaPlex stands is read from the disk: off the main thread.
        cx.spawn(async move |panel, cx| {
            let info = cx.background_spawn(async move { persona.local_status() }).await;
            _ = panel.update(cx, |panel, cx| {
                // Unless the backend said something newer meanwhile.
                if panel.local.is_none() {
                    panel.take_local(info);
                    cx.notify();
                }
            });
        })
        .detach();
        Self {
            engine: cx.new(|cx| Engine::new(META.id, Capability::S2s, THIS_COMPUTER, window, cx)),
            local: None,
            meter: Speedometer::default(),
            speed: String::new(),
            testing: false,
            test: None,
            problem: None,
        }
    }

    fn take_local(&mut self, next: LocalInfo) {
        let received = if let Weights::Downloading { received, .. } = next.model { Some(received) } else { None };
        self.speed = self.meter.read(received.filter(|_| next.setup == Setup::Ready), now_ms());
        self.local = Some(next);
    }

    /// Asks the backend for `job` off the main thread (it reads the disk and the credential store,
    /// and removing waits for the files); if it can't, the card says so, starting with `failed`.
    fn ask(&mut self, failed: &'static str, cx: &mut Context<Self>, job: impl FnOnce(&Persona) -> Res<()> + Send + 'static) {
        self.problem = None;
        let persona = cx.global::<Ain>().services.persona.clone();
        let asked = cx.background_spawn(async move { job(&persona).map_err(|e| e.to_string()) });
        cx.spawn(async move |panel, cx| {
            if let Err(why) = asked.await {
                _ = panel.update(cx, |panel, cx| {
                    panel.problem = Some(format!("{failed}: {why}"));
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Starts the server as a conversation would, and says how it went; or stops the test going on.
    fn test(&mut self, cx: &mut Context<Self>) {
        let persona = cx.global::<Ain>().services.persona.clone();
        if self.testing {
            persona.stop_test();
            return;
        }
        self.testing = true;
        self.test = Some(test_progress(""));
        // It waits for the server, minutes the first time.
        let asked = cx.background_spawn(async move { persona.test_local().map_err(|e| e.to_string()) });
        cx.spawn(async move |panel, cx| {
            let outcome = asked.await;
            _ = panel.update(cx, |panel, cx| {
                panel.testing = false;
                panel.test = Some(test_outcome(outcome));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The card for PersonaPlex on this computer: where it stands, and what can be done about it.
    fn local_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, danger, success) = (theme.muted_foreground, theme.danger, theme.success);
        let line = |text: String, color: Hsla| div().text_xs().text_color(color).child(text);
        let folder = Button::new("persona-folder").label("Show folder").small().on_click(cx.listener(|panel, _, _, cx| {
            panel.ask("Couldn't open PersonaPlex's folder", cx, Persona::open_local_dir);
        }));
        let mut text = caption("PersonaPlex", "", cx);
        let mut buttons = h_flex().gap_2().justify_end().child(folder);
        match &self.local {
            // Until the backend says where PersonaPlex stands, there is nothing to install, remove or download.
            None => text = text.child(line("Checking…".into(), muted)),
            Some(info) => {
                let (setup, weights) = (local_setup(info), weights_setup(info));
                let failed = matches!(info.setup, Setup::Error { .. }) || matches!(info.model, Weights::Error { .. });
                let detail = weights.as_ref().map_or_else(|| setup.detail.clone(), |weights| format!("{}{}", weights.detail, self.speed));
                text = text.child(line(detail, if failed { danger } else { muted })).child(note(info.dir.clone(), cx).truncate()).children(
                    weights.as_ref().and_then(|weights| weights.progress).map(|progress| progress_bar("persona-progress", progress)),
                );
                if offers_test(info, self.testing) {
                    let test = Button::new("persona-test")
                        .label(if self.testing { "Stop test" } else { "Test" })
                        .small()
                        .tooltip("Starts the server as a conversation would, and says how it went")
                        .on_click(cx.listener(|panel, _, _, cx| panel.test(cx)));
                    buttons = buttons.child(test);
                }
                // While the model downloads, Stop is its button; Remove waits.
                if weights.as_ref().is_none_or(|weights| weights.action != WeightsAction::Stop) {
                    let action = setup.action;
                    let button = Button::new("persona-setup").label(setup.label).small();
                    let button = match (action, setup.label) {
                        (LocalAction::Install, _) => button.primary(),
                        (LocalAction::Remove, "Remove") => button.danger(),
                        (LocalAction::Remove, _) => button,
                    };
                    buttons = buttons.child(button.on_click(cx.listener(move |panel, _, _, cx| match action {
                        LocalAction::Install => panel.ask("Couldn't install PersonaPlex", cx, Persona::install_local),
                        LocalAction::Remove => panel.ask("Couldn't remove PersonaPlex", cx, Persona::remove_local),
                    })));
                }
                if let Some(weights) = weights {
                    let action = weights.action;
                    let button = Button::new("persona-model").label(weights.label).small();
                    let button = if action == WeightsAction::Download { button.primary() } else { button };
                    buttons = buttons.child(button.on_click(cx.listener(move |panel, _, _, cx| match action {
                        WeightsAction::Download => panel.ask("Couldn't download PersonaPlex's model", cx, Persona::download_model),
                        WeightsAction::Stop => panel.ask("Couldn't stop the download", cx, |persona| {
                            persona.cancel_download();
                            Ok(())
                        }),
                    })));
                }
            }
        }
        // A test start of the server: how it goes, under the card's state.
        let text = text
            .children(self.test.as_ref().map(|test| match test {
                Test::Busy(said) => line(said.clone(), muted),
                Test::Passed(said) => line(said.clone(), success),
                Test::Failed(said) => line(said.clone(), danger),
            }))
            .children(self.problem.as_ref().map(|problem| line(problem.clone(), danger)));
        v_flex().gap_3().px_4().py_3().child(text).child(buttons)
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // An AI provider's server talks instead: nothing of this computer's PersonaPlex to set up.
        let local = is_local(META.id, cx).then(|| self.local_card(cx).into_any_element());
        panel().child(self.engine.clone()).children(local.map(|card| section("On this computer", vec![card], cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How a voice id reads: "NATF2" → "Natural, female 3"; anything else as it is. `VOICES` must follow it.
    fn voice_name(id: &str) -> String {
        let named = || {
            let kind = match id.get(..3)? {
                "NAT" => "Natural",
                "VAR" => "Varied",
                _ => return None,
            };
            let gender = match id.get(3..4)? {
                "F" => "female",
                "M" => "male",
                _ => return None,
            };
            let n = id.get(4..).filter(|n| n.len() == 1)?.parse::<u32>().ok()?;
            Some(format!("{kind}, {gender} {}", n + 1))
        };
        named().unwrap_or_else(|| id.to_string())
    }

    fn live(said: &str, speaking: bool) -> Phase {
        Phase::Live { level: 0.5, speaking, said: said.into() }
    }

    fn starting(line: &str) -> Phase {
        Phase::Starting { line: line.into() }
    }

    fn error(message: &str) -> Phase {
        Phase::Error { message: message.into() }
    }

    fn local(setup: Setup, model: Weights) -> LocalInfo {
        LocalInfo { dir: "/m".into(), running: false, model, setup }
    }

    #[test]
    fn the_pill_says_who_is_speaking_with_the_users_level_while_it_listens() {
        let busy = |text: &'static str| Some(Glance { mark: Some(Mark::Eq), wide: true, ..Glance::text(text) });
        assert_eq!(persona_glance(&starting(""), 0, 0), busy("Starting…"));
        assert_eq!(persona_glance(&Phase::Connecting, 0, 0), busy("Connecting…"));
        assert_eq!(
            persona_glance(&live("", false), 0, 0),
            Some(Glance { mark: Some(Mark::Mic), level: Some(0.5), wide: true, ..Glance::text("Listening") })
        );
        assert_eq!(persona_glance(&live("Hi", true), 0, 0), busy("Speaking"));
        assert_eq!(persona_glance(&Phase::Idle, 0, 0), None);
    }

    #[test]
    fn the_pill_shows_a_failure_while_it_is_fresh() {
        assert_eq!(
            persona_glance(&error("x"), 1000, 2000),
            Some(Glance { tone: Some(Tone::Alert), ..Glance::text("Conversation failed") })
        );
        assert_eq!(persona_glance(&error("x"), 1000, 9000), None);
    }

    #[test]
    fn says_what_each_phase_means() {
        assert!(status_text(&Phase::Idle).contains("Ctrl+Alt+T"));
        assert_eq!(status_text(&starting("")), "Starting PersonaPlex…");
        assert_eq!(status_text(&starting("Fetching 4 files: 25%")), "Starting PersonaPlex… Fetching 4 files: 25%");
        assert_eq!(status_text(&Phase::Connecting), "Connecting to PersonaPlex…");
        assert_eq!(status_text(&live("Hello there", true)), "“Hello there”");
        assert_eq!(status_text(&live("", false)), "Listening… say hello.");
        assert!(status_text(&error("Couldn't reach the PersonaPlex server at localhost:8998")).contains("Couldn't reach"));
        assert!(talking(&live("", false)) && talking(&starting("")) && talking(&Phase::Connecting) && !talking(&Phase::Idle));
    }

    #[test]
    fn offers_personaplexs_18_voices_by_name() {
        assert_eq!(VOICES.len(), 18);
        assert_eq!(VOICES.iter().map(|(id, _)| *id).collect::<Vec<_>>(), backend::VOICES);
        for (id, name) in VOICES {
            assert_eq!(voice_name(id), *name);
        }
        assert_eq!([voice_name("NATF2"), voice_name("VARM0"), voice_name("odd")], ["Natural, female 3", "Varied, male 1", "odd"]);
        assert_eq!([voice_name("NATF"), voice_name("NATX1"), voice_name("NATF12")], ["NATF", "NATX1", "NATF12"]);
    }

    #[test]
    fn its_settings_keep_the_engine_for_the_panel_and_this_computers_setup_for_the_form() {
        let field = |key: &str| META.options.iter().find(|field| field.key == key).copied();
        let kind = |key: &str| field(key).unwrap().kind;
        assert!(field("engine").unwrap().in_panel && matches!(kind("engine"), Kind::Text { default: "", .. }));
        assert!(matches!(kind("voice"), Kind::Choice { default: "NATF2", .. }) && !field("voice").unwrap().in_panel);
        assert!(matches!(kind("prompt"), Kind::Text { default: DEFAULT_PROMPT, multiline: true, .. }));
        assert!(matches!(kind("hfToken"), Kind::Secret { .. }));
        assert_eq!(kind("cpuOffload"), Kind::Toggle(false));
        assert!(matches!(kind("modelDir"), Kind::Folder { .. }));
        assert!(field("server").is_none());
    }

    #[test]
    fn binds_its_shortcut_as_an_action_with_no_popup() {
        let [command] = META.commands else { panic!("one command") };
        assert_eq!((command.id, command.shortcut, command.surface), ("talk", Some("Ctrl+Alt+KeyT"), Surface::Action));
        assert_eq!((META.glance, META.tab), (true, true));
    }

    #[test]
    fn the_card_shows_what_personaplex_lacks_and_how_far_it_is_until_it_is_ready() {
        let said = |info: LocalInfo| local_line(&info).map(|line| (line.detail, line.state));
        let line = local_line(&local(Setup::Missing, Weights::Missing)).unwrap();
        assert_eq!(
            (line.title.as_str(), line.detail.as_str(), line.state, line.progress),
            ("PersonaPlex", "Not installed", CardState::Missing, None)
        );
        assert_eq!(
            said(local(Setup::Installing { line: "Resolved 40 packages".into() }, Weights::Missing)),
            Some(("Installing…".into(), CardState::Downloading))
        );
        assert_eq!(said(local(Setup::Ready, Weights::Missing)), Some(("Model not downloaded yet".into(), CardState::Missing)));
        assert_eq!(
            said(local(Setup::Error { message: "uv failed".into() }, Weights::Missing)),
            Some(("Install failed: uv failed".into(), CardState::Error))
        );
        assert_eq!(
            local_line(&local(Setup::Ready, Weights::Downloading { received: 4_000_000_000, total: 16_000_000_000 })),
            Some(CardLine {
                title: "PersonaPlex".into(),
                detail: "Downloading… 4.0 GB of 16.0 GB".into(),
                progress: Some(0.25),
                state: CardState::Downloading,
                received: Some(4_000_000_000),
            })
        );
        assert_eq!(
            said(local(Setup::Ready, Weights::Error { message: "403 gated".into() })),
            Some(("Download failed: 403 gated".into(), CardState::Error))
        );
        assert_eq!(local_line(&local(Setup::Ready, Weights::Ready)), None);
    }

    #[test]
    fn says_where_personaplex_stands_on_this_computer() {
        let at = |setup, running| LocalInfo { running, ..local(setup, Weights::Missing) };
        let said = |setup, running| {
            let setup = local_setup(&at(setup, running));
            (setup.detail, setup.action, setup.label)
        };
        let installing = |line: &str| said(Setup::Installing { line: line.into() }, false);
        let (detail, action, label) = said(Setup::Missing, false);
        assert!(detail.contains("17 GB") && (action, label) == (LocalAction::Install, "Install"));
        assert_eq!(installing(""), ("Installing…".into(), LocalAction::Remove, "Cancel"));
        assert_eq!(installing("Resolved 40 packages").0, "Installing… Resolved 40 packages");
        assert_eq!(
            installing("Installing PyTorch for NVIDIA GPUs (about 2.5 GB)… 3:07").0,
            "Installing PyTorch for NVIDIA GPUs (about 2.5 GB)… 3:07",
            "the install's own steps stand alone"
        );
        let (detail, action, label) = said(Setup::Ready, false);
        assert!(detail.contains("10 minutes") && (action, label) == (LocalAction::Remove, "Remove"));
        assert_eq!(said(Setup::Ready, true).0, "Installed, running now");
        assert_eq!(
            said(Setup::Error { message: "uv failed".into() }, false),
            ("Install failed: uv failed".into(), LocalAction::Install, "Retry")
        );
    }

    #[test]
    fn offers_to_download_the_model_once_installed_until_it_is_there() {
        let weights = |setup, model| weights_setup(&local(setup, model));
        assert_eq!(weights(Setup::Missing, Weights::Missing), None);
        let missing = weights(Setup::Ready, Weights::Missing).unwrap();
        assert_eq!((missing.action, missing.label, missing.progress), (WeightsAction::Download, "Download · 17 GB", None));
        assert!(missing.detail.contains("Hugging Face token"));
        assert_eq!(
            weights(Setup::Ready, Weights::Downloading { received: 0, total: 0 }),
            Some(WeightsSetup { detail: "Downloading…".into(), action: WeightsAction::Stop, label: "Stop", progress: Some(0.0) })
        );
        let halfway = weights(Setup::Ready, Weights::Downloading { received: 6_900_000_000, total: 16_700_000_000 }).unwrap();
        assert_eq!(halfway.detail, "Downloading… 6.9 GB of 16.7 GB");
        assert!((halfway.progress.unwrap() - 0.413).abs() < 0.001);
        assert_eq!(
            weights(Setup::Ready, Weights::Error { message: "403 gated".into() }),
            Some(WeightsSetup {
                detail: "Download failed: 403 gated".into(),
                action: WeightsAction::Download,
                label: "Retry",
                progress: None
            })
        );
        assert_eq!(weights(Setup::Ready, Weights::Ready), None);
    }

    #[test]
    fn offers_a_test_only_once_installed_and_not_while_the_model_downloads() {
        assert!(!offers_test(&local(Setup::Missing, Weights::Missing), false));
        assert!(!offers_test(&local(Setup::Installing { line: String::new() }, Weights::Missing), false));
        assert!(!offers_test(&local(Setup::Ready, Weights::Downloading { received: 1, total: 2 }), false));
        assert!(offers_test(&local(Setup::Ready, Weights::Missing), false));
        assert!(offers_test(&local(Setup::Ready, Weights::Ready), false));
        assert!(offers_test(&local(Setup::Missing, Weights::Missing), true), "a test going on can be stopped");
    }

    #[test]
    fn says_how_a_test_of_the_server_goes_and_how_it_ended() {
        assert_eq!(test_progress(""), Test::Busy("Starting PersonaPlex…".into()));
        assert_eq!(test_progress("Loading the model"), Test::Busy("Starting PersonaPlex… Loading the model".into()));
        assert_eq!(
            test_outcome(Ok(8998)),
            Test::Passed("Running: PersonaPlex answered on port 8998. It stops after 10 minutes unused.".into())
        );
        assert_eq!(test_outcome(Err("cancelled".into())), Test::Failed("Test stopped.".into()));
        assert_eq!(test_outcome(Err("CUDA out of memory".into())), Test::Failed("It didn't start: CUDA out of memory".into()));
    }

    #[test]
    fn its_own_engine_is_personaplex_on_this_computer() {
        assert!(THIS_COMPUTER.detail.contains("PersonaPlex") && THIS_COMPUTER.label == "On this computer");
        assert!(META.settings_panel.is_some());
    }

    #[test]
    fn the_speed_follows_only_the_weights_download() {
        let mut view = Conversation { phase: Phase::Idle, since: 0, local: None, meter: Speedometer::default(), speed: String::new() };
        view.take_local(local(Setup::Ready, Weights::Downloading { received: 1, total: 2 }));
        assert_eq!((view.speed.as_str(), view.local.is_some()), ("", true));
        view.take(Phase::Connecting);
        assert!(view.since > 0 && view.phase == Phase::Connecting);
    }
}
