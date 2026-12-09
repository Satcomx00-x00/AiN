//! Speech to text at the cursor: the tab starts and stops a dictation and shows what was typed, the
//! pill follows it. The speech model is chosen, downloaded and stored in Settings; the tab only
//! shows it, and points there until it is ready.
//!
//! The parts the speech widgets share live here too: the round main button, the status line, the
//! model card and how a download is worded. What their Settings panels share is in `speech_settings`.

use std::{
    mem::discriminant,
    time::{SystemTime, UNIX_EPOCH},
};

use ain_core::{
    features::{
        ModelInfo, Status,
        dictation::{self as backend, Delivery, Phase},
    },
    popup::Surface,
    providers::Provider,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Context, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px,
};
use serde::Deserialize;
use serde_json::Value;

use super::speech_settings::{Capability, Engine, Entry, Menu, Models, ON_THIS_COMPUTER, field, in_window, is_local, panel, section};
use crate::{
    app::{self, Ain},
    options::{Field, Kind},
    ui::{self, Look, mix},
    widget::{self, Command, Glance, Mark, Meta, Tone, Widget, mount},
};

/// The speech models on offer, as `(id, name)`; the ids and order match the backend's `MODELS`.
const MODELS: &[(&str, &str)] = &[
    ("parakeet-v3", "Parakeet TDT v3"),
    ("parakeet-v2", "Parakeet TDT v2"),
    ("whisper-turbo", "Whisper large-v3 turbo"),
    ("whisper-small", "Whisper small"),
    ("whisper-base", "Whisper base"),
    ("sense-voice", "SenseVoice"),
    ("moonshine-base", "Moonshine base"),
];

/// What a speech model understands, and what it's good at.
fn about(id: &str) -> &'static str {
    match id {
        "parakeet-v3" => "25 European languages, fast and accurate",
        "parakeet-v2" => "English only, the most accurate in English",
        "whisper-turbo" => "99 languages, the most accurate, slower",
        "whisper-small" => "99 languages, a good balance",
        "whisper-base" => "99 languages, light and quick, less accurate",
        "sense-voice" => "Chinese, Cantonese, English, Japanese, Korean",
        "moonshine-base" => "English only, very fast",
        _ => "",
    }
}

/// The engine options every AI feature has: the AI provider that runs it ("" for its own model on
/// this computer), and that provider's model. Settings' engine picker draws them.
pub(super) const ENGINE: Field = Field::new("engine", "Engine", Kind::Text { default: "", placeholder: "", multiline: false }).in_panel();
pub(super) const REMOTE_MODEL: Field =
    Field::new("remoteModel", "Provider model", Kind::Text { default: "", placeholder: "", multiline: false }).in_panel();
/// The chosen model stays in memory, ready at once, alongside the other features' models.
pub(super) const KEEP_LOADED: Field = Field::new("keepLoaded", "Keep the model loaded", Kind::Toggle(false))
    .hint("Ready at once, at the cost of its memory; otherwise it is let go after 10 minutes unused.");
pub(super) const MODEL_DIR: Field = Field::new("modelDir", "Model folder", Kind::Folder { placeholder: "Default folder" });

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    panel_height: Some(200.0),
    options: &[
        Field::new(
            "mode",
            "Shortcut",
            Kind::Choice { default: "toggle", choices: &[("toggle", "Press to start and stop"), ("hold", "Hold to talk")] },
        ),
        // These are drawn by the settings panel, which knows the providers, the microphones and the downloads.
        ENGINE,
        REMOTE_MODEL,
        Field::new("microphone", "Microphone", Kind::Text { default: "", placeholder: "", multiline: false }).in_panel(),
        Field::new("model", "Speech model", Kind::Choice { default: MODELS[0].0, choices: MODELS }).in_panel(),
        MODEL_DIR,
        KEEP_LOADED,
        Field::new("trailingSpace", "Space after the text", Kind::Toggle(true)),
    ],
    commands: &[Command {
        id: "toggle",
        label: "Dictate",
        description: "Types what you say where the cursor is.",
        shortcut: Some("Ctrl+Alt+KeyD"),
        surface: Surface::Action,
    }],
    settings_panel: Some(|window, cx| cx.new(|cx| Panel::new(window, cx)).into()),
    ..Meta::new(
        "dictation",
        "Dictation",
        "Speech to text, on this computer or by an AI provider.",
        r#"<rect x="5.75" y="1.75" width="4.5" height="8" rx="2.25"/><path d="M3.25 7.5a4.75 4.75 0 0 0 9.5 0M8 12.25v2"/>"#,
        |cx| mount(cx, Dictation::new),
    )
};

/// The main button's icon while it stops what is going on.
pub(super) const STOP: &str = r#"<rect x="4.5" y="4.5" width="7" height="7" rx="1.5" fill="currentColor" stroke="none"/>"#;
/// How long a result stays on the pill.
const SHOW_DONE_MS: u64 = 2500;
/// How long a problem stays on the pill.
pub(super) const SHOW_PROBLEM_MS: u64 = 5000;
/// The pill's tint while the microphone listens.
const LISTENING: u32 = 0xff453a;
/// The modifier for copy and paste, as people call it on this system.
const PRIMARY_KEY: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };

/// Unix time in milliseconds: when a phase began, to be compared with a glance's `now`.
pub(super) fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Opens Settings on `target`'s card (a widget's id): where to set it up, rather than in the island.
pub(super) fn open_settings(target: &str, cx: &mut App) {
    crate::app::open_settings(cx, Some(&format!("widgets:{target}")));
}

/// The name of the model with this id, or of the default one.
fn model_name(id: &str) -> &'static str {
    MODELS.iter().find(|(model, _)| *model == id).unwrap_or(&MODELS[0]).1
}

/// Minutes and seconds, as "1:05".
pub fn clock(seconds: f32) -> String {
    let whole = seconds.max(0.0) as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// The pill while dictating: a recording dot and the time, then a brief result. `since` is when the phase began.
pub fn dictation_glance(phase: &Phase, since: u64, now: u64) -> Option<Glance> {
    let age = now.saturating_sub(since);
    match phase {
        Phase::Listening { level, seconds } => {
            Some(Glance { mark: Some(Mark::Rec), level: Some(*level), wide: true, ..Glance::text(clock(*seconds)) })
        }
        Phase::Transcribing => Some(Glance { mark: Some(Mark::Eq), wide: true, ..Glance::text("Transcribing…") }),
        Phase::Done { text, delivery } => {
            let said = if text.is_empty() {
                "Nothing heard"
            } else if *delivery == Some(Delivery::Copied) {
                "Copied"
            } else {
                "Typed"
            };
            (age < SHOW_DONE_MS).then(|| Glance { tone: Some(Tone::Muted), ..Glance::text(said) })
        }
        Phase::NeedsModel => {
            (age < SHOW_PROBLEM_MS).then(|| Glance { tone: Some(Tone::Alert), wide: true, ..Glance::text("Get the model first") })
        }
        Phase::Error { .. } => (age < SHOW_PROBLEM_MS).then(|| Glance { tone: Some(Tone::Alert), ..Glance::text("Dictation failed") }),
        Phase::Idle => None,
    }
}

/// The line next to the mic button; after a dictation, what was typed.
pub fn status_text(phase: &Phase) -> String {
    match phase {
        Phase::Idle => "Press the dictation shortcut (Ctrl+Alt+D) and speak: the words are typed where your cursor is, or copied to paste where the system doesn't allow typing.".into(),
        Phase::NeedsModel => "Choose and download a speech model in Settings to start dictating.".into(),
        Phase::Listening { .. } => "Listening… press the shortcut again to finish.".into(),
        Phase::Transcribing => "Transcribing…".into(),
        Phase::Done { text, .. } if text.is_empty() => "Nothing heard. Try again a little closer to the mic.".into(),
        Phase::Done { text, delivery: Some(Delivery::Copied) } => format!("“{text}” — copied, paste it with {PRIMARY_KEY}+V."),
        Phase::Done { text, .. } => format!("“{text}”"),
        Phase::Error { message } => message.clone(),
    }
}

/// What runs a feature, in a few words, when its "engine" option picks an AI provider; `None` on
/// this computer. `providers` are the settings' own, as saved.
pub(super) fn remote_name(providers: &[Value], engine: &str, model: &str) -> Option<String> {
    if engine.is_empty() {
        return None;
    }
    let provider = providers.iter().filter_map(|p| Provider::deserialize(p).ok()).find(|p| p.id == engine);
    let name = provider.map_or_else(|| "Removed provider".to_string(), |p| p.name);
    Some(format!("{name} · {}", if model.is_empty() { "no model chosen" } else { model }))
}

/// `remote_name` for `widget`, from the settings as they are now.
pub(super) fn remote_of(widget: &str, cx: &App) -> Option<String> {
    let settings = &cx.global::<Ain>().settings;
    remote_name(&settings.providers, settings.text(widget, "engine").unwrap_or(""), settings.text(widget, "remoteModel").unwrap_or(""))
}

/// A download's size: in MB, or GB from 1 GB on (the conversation model is about 17).
pub(super) fn size(bytes: u64) -> String {
    let bytes = bytes as f64;
    if bytes >= 1e9 { format!("{:.1} GB", bytes / 1e9) } else { format!("{} MB", (bytes / 1e6).round()) }
}

/// How far a download is (0–1), from what was received of the total; 0 while the total is unknown.
pub(super) fn progress_of(received: u64, total: u64) -> f32 {
    if total == 0 { 0.0 } else { (received as f64 / total as f64).min(1.0) as f32 }
}

/// What a download says: how much was received of how much, once the total is known.
pub(super) fn downloading(received: u64, total: u64) -> String {
    if total == 0 { "Downloading…".into() } else { format!("Downloading… {} of {}", size(received), size(total)) }
}

/// A download's speed: in KB/s, or MB/s from 1 MB/s on.
fn rate(bytes_per_second: f64) -> String {
    if bytes_per_second >= 1e6 {
        format!("{:.1} MB/s", bytes_per_second / 1e6)
    } else {
        format!("{} KB/s", (bytes_per_second / 1e3).round())
    }
}

/// How long the speed is averaged over: long enough to smooth it, short enough to follow it.
const SPEED_WINDOW_MS: u64 = 5000;

/// Follows a download's bytes as they are reported, and says its speed over the last few seconds.
#[derive(Debug, Default)]
pub(super) struct Speedometer {
    /// `(when, bytes received by then)`, oldest first.
    samples: Vec<(u64, u64)>,
}

impl Speedometer {
    /// The speed (" · 36.1 MB/s") now that `received` bytes are there at `at` (Unix ms); nothing
    /// until it has a second of them, nor when given `None` (no download), which starts it over,
    /// as does fewer bytes than before (a new download).
    pub(super) fn read(&mut self, received: Option<u64>, at: u64) -> String {
        let Some(received) = received else {
            self.samples.clear();
            return String::new();
        };
        if self.samples.last().is_some_and(|last| received < last.1) {
            self.samples.clear();
        }
        self.samples.push((at, received));
        // The oldest goes once the next is already old enough to measure from.
        while self.samples.len() > 2 && at.saturating_sub(self.samples[1].0) >= SPEED_WINDOW_MS {
            self.samples.remove(0);
        }
        let (began, had) = self.samples[0];
        let span = at.saturating_sub(began);
        if span < 1000 { String::new() } else { format!(" · {}", rate((received - had) as f64 / span as f64 * 1000.0)) }
    }
}

/// The state a model card is in: ready (nothing to set up), downloading (Settings can stop it), or another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CardState {
    Missing,
    Downloading,
    Ready,
    Error,
}

/// A line of the tab's model card.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct CardLine {
    pub title: String,
    pub detail: String,
    /// How far a download is (0–1), drawn as a bar; none when nothing downloads.
    pub progress: Option<f32>,
    pub state: CardState,
    /// The bytes received while downloading, for its speed.
    pub received: Option<u64>,
}

/// What the tab says about the chosen model (`name`): read-only, since it is managed in Settings.
pub(super) fn model_line(name: &str, status: &Status) -> CardLine {
    let line = |detail: String, state| CardLine { title: name.to_string(), detail, progress: None, state, received: None };
    match status {
        Status::Missing { .. } => line("Not downloaded yet".into(), CardState::Missing),
        Status::Downloading { received, total } => CardLine {
            progress: Some(progress_of(*received, *total)),
            received: Some(*received),
            ..line(downloading(*received, *total), CardState::Downloading)
        },
        Status::Ready => line("Ready".into(), CardState::Ready),
        Status::Error { message } => line(format!("Download failed: {message}"), CardState::Error),
    }
}

/// The card's line for a feature run by `remote` (an AI provider's model) when there is one, else
/// by its own model `name` in the state `status`. A provider needs nothing downloaded: it is ready.
pub(super) fn engine_line(remote: Option<String>, name: &str, status: &Status) -> CardLine {
    match remote {
        Some(remote) => model_line(&remote, &Status::Ready),
        None => model_line(name, status),
    }
}

/// A small rounded button beside the text; `strong` when it is the thing to do next.
pub(super) fn chip(id: &'static str, label: &'static str, strong: bool, look: &Look) -> Stateful<Div> {
    let fg = look.fg;
    let chip = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(px(28.0))
        .px(px(12.0))
        .rounded_full()
        .text_size(px(12.0))
        .whitespace_nowrap()
        .cursor_pointer()
        .child(label);
    if strong {
        chip.bg(look.accent).text_color(look.on_accent)
    } else {
        chip.bg(look.faint).text_color(look.muted).hover(move |chip| chip.text_color(fg))
    }
}

/// The round button a speech tab starts and stops from, drawing `markup`: red while `active`
/// (recording, reading, talking), faded when it can't be pressed. Give it an `on_click` when `enabled`.
pub(super) fn main_button(id: &'static str, markup: &'static str, active: bool, enabled: bool, look: &Look) -> Stateful<Div> {
    let fill = if active { look.palette.hot } else { look.palette.accent };
    let button = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(44.0))
        .rounded_full()
        .bg(ui::color(fill))
        .child(ui::icon(markup).size(px(16.0)).text_color(look.on_accent));
    if enabled { button.cursor_pointer().hover(move |button| button.bg(mix(0xffffff, fill, 0.2))) } else { button.opacity(0.4) }
}

/// The line next to the main button; a `quote` (what was said) keeps to two lines.
pub(super) fn status(text: String, quote: bool) -> Div {
    div().text_size(px(12.5)).line_height(px(17.5)).line_clamp(if quote { 2 } else { 4 }).child(SharedString::from(text))
}

/// The slim bar that follows the microphone's level (0–1).
pub(super) fn level_bar(level: f32, look: &Look) -> impl IntoElement {
    ui::bar(level, 3.0, look.hot, look)
}

/// A speech tab's top row: the main button, then the status with the level under it while there
/// is one, then a chip when there is one.
pub(super) fn head(main: Stateful<Div>, status: Div, level: Option<f32>, chip: Option<Stateful<Div>>, look: &Look) -> Div {
    let now = div().flex_1().min_w_0().flex().flex_col().gap(px(8.0)).child(status).children(level.map(|level| level_bar(level, look)));
    div().flex().items_center().gap(px(14.0)).child(main).child(now).children(chip)
}

/// A speech tab: its top row, over its model card when it has one to show.
pub(super) fn tab(head: Div, card: Option<Div>) -> Div {
    div().flex().flex_col().gap(px(12.0)).child(head).children(card)
}

/// The tab's card for the chosen model, read-only, with a way to `target`'s settings until it is
/// ready. `speed` follows the detail while it downloads.
pub(super) fn card(line: &CardLine, speed: &str, target: &'static str, look: &Look) -> Div {
    let ready = line.state == CardState::Ready;
    let title = div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .font_weight(FontWeight::SEMIBOLD)
        .children(ready.then(|| div().size(px(6.0)).flex_none().rounded_full().bg(look.ok)))
        .child(div().min_w_0().truncate().child(SharedString::from(line.title.clone())));
    let detail = div()
        .truncate()
        .text_color(if line.state == CardState::Error { look.hot } else { look.muted })
        .child(SharedString::from(format!("{}{speed}", line.detail)));
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .text_size(px(12.0))
        .child(title)
        .child(detail)
        .children(line.progress.map(|progress| div().mt(px(4.0)).child(ui::bar(progress, 3.0, look.accent, look))));
    // Ready, there's nothing to set up; while downloading, Settings is where it can be stopped.
    let set_up = (!ready).then(|| {
        let downloading = line.state == CardState::Downloading;
        chip("set-up", if downloading { "Settings" } else { "Set up in Settings" }, !downloading, look)
            .on_click(move |_, _, cx| open_settings(target, cx))
    });
    div().flex().items_center().gap(px(10.0)).px(px(12.0)).py(px(8.0)).rounded(px(12.0)).bg(look.faint).child(text).children(set_up)
}

pub struct Dictation {
    phase: Phase,
    /// When the phase began, in Unix milliseconds.
    since: u64,
    model: ModelInfo,
    /// What the last dictation heard: what "Copy" copies.
    last_text: String,
    meter: Speedometer,
    /// The model's download speed, as the card says it.
    speed: String,
}

impl Dictation {
    fn new(cx: &mut Context<Self>) -> Self {
        widget::follow::<backend::PhaseChanged, _>(cx, |view, event, cx| {
            view.take(event.0);
            cx.notify();
        });
        widget::follow::<backend::ModelChanged, _>(cx, |view, event, cx| {
            view.take_model(event.0);
            cx.notify();
        });
        let dictation = &cx.global::<Ain>().services.dictation;
        let mut view = Self {
            phase: Phase::Idle,
            since: 0,
            model: dictation.model_status(),
            last_text: String::new(),
            meter: Speedometer::default(),
            speed: String::new(),
        };
        view.phase = dictation.state();
        view
    }

    fn take(&mut self, next: Phase) {
        if discriminant(&next) != discriminant(&self.phase) {
            self.since = now_ms();
        }
        if let Phase::Done { text, .. } = &next {
            self.last_text = text.clone();
        }
        self.phase = next;
    }

    fn take_model(&mut self, next: ModelInfo) {
        let received = if let Status::Downloading { received, .. } = next.status { Some(received) } else { None };
        self.speed = self.meter.read(received, now_ms());
        self.model = next;
    }
}

impl Widget for Dictation {
    fn glance(&self, now: u64, _: &App) -> Option<Glance> {
        dictation_glance(&self.phase, self.since, now)
    }

    fn ambient(&self) -> Option<u32> {
        matches!(self.phase, Phase::Listening { .. }).then_some(LISTENING)
    }
}

impl Render for Dictation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let remote = remote_of(META.id, cx);
        let level = if let Phase::Listening { level, .. } = self.phase { Some(level) } else { None };
        let heard = matches!(&self.phase, Phase::Done { text, .. } if !text.is_empty());
        let enabled = self.phase != Phase::Transcribing && (remote.is_some() || self.model.status == Status::Ready);

        let mut main = main_button("dictate", if level.is_some() { STOP } else { META.icon }, level.is_some(), enabled, &look);
        if enabled {
            main = main.on_click(cx.listener(|_, _, _, cx| {
                if let Err(e) = cx.global::<Ain>().services.dictation.control(backend::Command::Toggle) {
                    eprintln!("ain: dictation: {e}");
                }
            }));
        }
        let copy = heard.then(|| {
            chip("copy", "Copy", false, &look).on_click(cx.listener(|view, _, _, cx| {
                let (clipboard, text) = (cx.global::<Ain>().services.clipboard.clone(), view.last_text.clone());
                // Another app may be holding the clipboard: it is waited for off the main thread.
                cx.background_spawn(async move {
                    if let Err(e) = clipboard.copy(text) {
                        eprintln!("ain: dictation: couldn't copy the text: {e}");
                    }
                })
                .detach();
            }))
        });
        let line = engine_line(remote, model_name(self.model.model), &self.model.status);
        tab(head(main, status(status_text(&self.phase), heard), level, copy, &look), Some(card(&line, &self.speed, META.id, &look)))
    }
}

/// The microphones to choose from, given those connected as `(id, name)`: the system's default
/// first, and the chosen one even if it's unplugged.
fn mic_entries(connected: &[(String, String)], chosen: &str) -> Vec<Entry> {
    let known = chosen.is_empty() || connected.iter().any(|(id, _)| id == chosen);
    let mut entries = vec![Entry::new("", "System default")];
    entries.extend(connected.iter().map(|(id, name)| Entry::new(id.clone(), name.clone())));
    if !known {
        entries.push(Entry::new(chosen.to_string(), "Disconnected microphone").detail("The system default is used meanwhile"));
    }
    entries
}

/// Dictation's part of its Settings page: the microphone, what runs it, and on this computer the
/// speech model with its download.
struct Panel {
    window: AnyWindowHandle,
    engine: Entity<Engine>,
    models: Models,
    mics: Menu,
    /// The microphones connected when the system was last asked, as `(id, name)`.
    connected: Vec<(String, String)>,
    _settings: Subscription,
    _activation: Subscription,
}

impl Panel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        widget::follow::<backend::ModelChanged, _>(cx, |panel, event, cx| {
            panel.models.take(event.0);
            in_window(panel.window, cx, Self::sync);
            cx.notify();
        });
        let save = |key: &'static str| {
            move |_: &mut Self, value: &str, _: &mut Window, cx: &mut Context<Self>| {
                let value = value.to_string();
                app::save(cx, |settings| settings.set_option(META.id, key, value.into()));
            }
        };
        let dictation = cx.global::<Ain>().services.dictation.clone();
        let info = dictation.model_status();
        let chosen = Self::microphone(cx);
        let panel = Self {
            window: window.window_handle(),
            engine: cx.new(|cx| Engine::new(META.id, Capability::Stt, ON_THIS_COMPUTER, window, cx)),
            models: Models::new("Speech model", MODELS, about, backend::models(), dictation, info, window, cx, save("model")),
            mics: Menu::new(mic_entries(&[], &chosen), &chosen, window, cx, save("microphone")),
            connected: Vec::new(),
            _settings: cx.observe_global_in::<Ain>(window, |panel, window, cx| {
                panel.sync(window, cx);
                cx.notify();
            }),
            // Microphones come and go: look again whenever the window comes back to the front.
            _activation: cx.observe_window_activation(window, |panel, window, cx| {
                if window.is_window_active() {
                    panel.list_microphones(window, cx);
                }
            }),
        };
        panel.list_microphones(window, cx);
        panel
    }

    /// The microphone the settings pick; "" for the system's default one.
    fn microphone(cx: &App) -> String {
        cx.global::<Ain>().settings.text(META.id, "microphone").unwrap_or("").to_string()
    }

    /// Asks the system which microphones are connected. It can take a moment: off the main thread.
    fn list_microphones(&self, window: &mut Window, cx: &mut Context<Self>) {
        let listing = cx.background_spawn(async { backend::microphones() });
        cx.spawn_in(window, async move |panel, cx| {
            let connected = listing.await.into_iter().map(|microphone| (microphone.id, microphone.name)).collect();
            _ = panel.update_in(cx, |panel, window, cx| {
                panel.connected = connected;
                panel.sync(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows the models and the microphones as they are now.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.models.sync(window, cx);
        let chosen = Self::microphone(cx);
        self.mics.show(mic_entries(&self.connected, &chosen), &chosen, window, cx);
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let microphone =
            field("Microphone", "What dictation listens with, and conversations too.", self.mics.render(320.0, "Microphone"), cx);
        panel()
            .child(section("Microphone", vec![microphone], cx))
            .child(self.engine.clone())
            .when(is_local(META.id, cx), |panel| panel.child(section("On this computer", self.models.rows(cx), cx)))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn done(text: &str, delivery: Option<Delivery>) -> Phase {
        Phase::Done { text: text.into(), delivery }
    }

    fn error(message: &str) -> Phase {
        Phase::Error { message: message.into() }
    }

    #[test]
    fn the_pill_shows_the_recording_with_its_time_and_level() {
        let listening = Phase::Listening { level: 0.3, seconds: 65.4 };
        assert_eq!(
            dictation_glance(&listening, 0, 99_000),
            Some(Glance { mark: Some(Mark::Rec), level: Some(0.3), wide: true, ..Glance::text("1:05") })
        );
        assert_eq!((clock(0.0), clock(4.9), clock(600.0)), ("0:00".into(), "0:04".into(), "10:00".into()));
    }

    #[test]
    fn the_pill_shows_transcribing_for_as_long_as_it_lasts_and_problems_briefly() {
        let alert = |text: &'static str, wide| Some(Glance { tone: Some(Tone::Alert), wide, ..Glance::text(text) });
        assert_eq!(
            dictation_glance(&Phase::Transcribing, 0, 99_000),
            Some(Glance { mark: Some(Mark::Eq), wide: true, ..Glance::text("Transcribing…") })
        );
        assert_eq!(dictation_glance(&Phase::NeedsModel, 1000, 2000), alert("Get the model first", true));
        assert_eq!(dictation_glance(&Phase::NeedsModel, 1000, 6000), None);
        assert_eq!(dictation_glance(&error("x"), 1000, 2000), alert("Dictation failed", false));
        assert_eq!(dictation_glance(&error("x"), 1000, 6000), None);
        assert_eq!(dictation_glance(&Phase::Idle, 0, 0), None);
    }

    #[test]
    fn the_pill_says_briefly_how_the_text_was_handed_over() {
        let muted = |text: &'static str| Some(Glance { tone: Some(Tone::Muted), ..Glance::text(text) });
        assert_eq!(dictation_glance(&done("Hi", Some(Delivery::Typed)), 1000, 2000), muted("Typed"));
        assert_eq!(dictation_glance(&done("Hi", Some(Delivery::Copied)), 1000, 2000), muted("Copied"));
        assert_eq!(dictation_glance(&done("", None), 1000, 2000), muted("Nothing heard"));
        assert_eq!(dictation_glance(&done("Hi", Some(Delivery::Typed)), 1000, 3500), None);
    }

    #[test]
    fn the_tab_says_what_to_do_what_was_typed_and_what_went_wrong() {
        assert!(status_text(&Phase::Idle).contains("Ctrl+Alt+D"));
        assert_eq!(status_text(&Phase::Listening { level: 0.3, seconds: 4.0 }), "Listening… press the shortcut again to finish.");
        assert_eq!(status_text(&Phase::Transcribing), "Transcribing…");
        assert_eq!(status_text(&done("Hello there", Some(Delivery::Typed))), "“Hello there”");
        assert_eq!(status_text(&done("Hello", Some(Delivery::Copied))), format!("“Hello” — copied, paste it with {PRIMARY_KEY}+V."));
        assert_eq!(status_text(&done("", None)), "Nothing heard. Try again a little closer to the mic.");
        assert_eq!(status_text(&Phase::NeedsModel), "Choose and download a speech model in Settings to start dictating.");
        assert_eq!(status_text(&error("The microphone is in use")), "The microphone is in use");
    }

    #[test]
    fn names_the_provider_that_runs_a_feature() {
        let providers = [json!({ "id": "lab", "name": "Lab", "preset": "custom", "baseUrl": "http://lab/v1", "auth": { "kind": "none" } })];
        assert_eq!(remote_name(&providers, "", "whisper-1"), None);
        assert_eq!(remote_name(&providers, "lab", "whisper-1").as_deref(), Some("Lab · whisper-1"));
        assert_eq!(remote_name(&providers, "lab", "").as_deref(), Some("Lab · no model chosen"));
        assert_eq!(remote_name(&providers, "gone", "tts-1").as_deref(), Some("Removed provider · tts-1"));
    }

    #[test]
    fn the_card_says_where_the_model_stands() {
        let missing = model_line("Whisper small", &Status::Missing { size: 375_000_000 });
        assert_eq!(
            (missing.title.as_str(), missing.detail.as_str(), missing.state),
            ("Whisper small", "Not downloaded yet", CardState::Missing)
        );
        let halfway = model_line("Whisper small", &Status::Downloading { received: 1, total: 4 });
        assert_eq!((halfway.progress, halfway.received, halfway.state), (Some(0.25), Some(1), CardState::Downloading));
        assert_eq!(model_line("Whisper small", &Status::Ready).detail, "Ready");
        let failed = model_line("Whisper small", &Status::Error { message: "network: timed out".into() });
        assert_eq!((failed.detail.as_str(), failed.state), ("Download failed: network: timed out", CardState::Error));
        assert_eq!(model_name("whisper-small"), "Whisper small");
        assert_eq!(model_name("gone"), "Parakeet TDT v3");
    }

    #[test]
    fn a_providers_model_needs_nothing_downloaded() {
        let missing = Status::Missing { size: 375_000_000 };
        let remote = engine_line(Some("Lab · whisper-1".into()), "Whisper small", &missing);
        assert_eq!((remote.title.as_str(), remote.state), ("Lab · whisper-1", CardState::Ready));
        assert_eq!(engine_line(None, "Whisper small", &missing).state, CardState::Missing);
    }

    #[test]
    fn words_a_download_by_its_size() {
        assert_eq!(size(375_000_000), "375 MB");
        assert_eq!(size(17_000_000_000), "17.0 GB");
        assert_eq!(downloading(0, 0), "Downloading…");
        assert_eq!(downloading(6_900_000_000, 16_700_000_000), "Downloading… 6.9 GB of 16.7 GB");
        assert_eq!(progress_of(1, 0), 0.0);
        assert_eq!(progress_of(9, 4), 1.0);
        assert_eq!((rate(36_100_000.0), rate(512_400.0)), ("36.1 MB/s".into(), "512 KB/s".into()));
    }

    #[test]
    fn measures_a_downloads_speed_over_its_last_seconds() {
        let mut meter = Speedometer::default();
        assert_eq!(meter.read(Some(6_800_000_000), 10_000), "");
        assert_eq!(meter.read(Some(6_810_000_000), 10_500), "", "not a second of it yet");
        assert_eq!(meter.read(Some(6_872_000_000), 12_000), " · 36.0 MB/s");
        // Fewer bytes than before: a new download, measured from its start.
        assert_eq!(meter.read(Some(1_000_000), 13_000), "");
        assert_eq!(meter.read(Some(3_000_000), 15_000), " · 1.0 MB/s");
        assert_eq!(meter.read(None, 16_000), "");
        assert_eq!(meter.read(Some(9_000_000), 17_000), "");
    }

    #[test]
    fn the_speed_forgets_what_is_older_than_its_window() {
        let mut meter = Speedometer::default();
        meter.read(Some(0), 0);
        meter.read(Some(100_000_000), 1000);
        meter.read(Some(100_000_000), 6000);
        // Measured from the sample at 1 s: nothing came since.
        assert_eq!(meter.read(Some(100_000_000), 7000), " · 0 KB/s");
    }

    #[test]
    fn its_settings_keep_the_model_and_the_microphone_for_the_panel() {
        let field = |key: &str| META.options.iter().find(|field| field.key == key).copied().unwrap();
        assert!(field("model").in_panel && matches!(field("model").kind, Kind::Choice { default: "parakeet-v3", .. }));
        assert!(field("microphone").in_panel && field("engine").in_panel && field("remoteModel").in_panel);
        assert!(matches!(field("microphone").kind, Kind::Text { default: "", .. }));
        assert!(matches!(field("modelDir").kind, Kind::Folder { .. }) && !field("modelDir").in_panel);
        assert_eq!(field("keepLoaded").kind, Kind::Toggle(false));
        assert_eq!(field("trailingSpace").kind, Kind::Toggle(true));
        assert!(!field("mode").in_panel);
    }

    #[test]
    fn offers_every_speech_model_of_the_backend_and_says_what_each_is() {
        let ids: Vec<&str> = MODELS.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, backend::models().iter().map(|(id, _)| *id).collect::<Vec<_>>());
        assert!(ids.iter().all(|id| !about(id).is_empty()) && about("gone").is_empty());
        let entries = super::super::speech_settings::model_entries(MODELS, about, &backend::models(), &["whisper-base"]);
        assert_eq!(
            (entries[0].label.as_ref(), entries[0].detail.as_ref(), entries[0].meta.as_ref(), entries[0].badge.as_ref()),
            ("Parakeet TDT v3", "25 European languages, fast and accurate", "670 MB", "")
        );
        assert_eq!((entries[4].value.as_ref(), entries[4].badge.as_ref()), ("whisper-base", "Downloaded"));
        assert!(META.settings_panel.is_some());
    }

    #[test]
    fn offers_the_systems_default_microphone_first_and_the_chosen_one_even_unplugged() {
        let connected = [("usb".to_string(), "USB microphone".to_string())];
        let said =
            |entries: Vec<Entry>| entries.into_iter().map(|entry| (entry.value.to_string(), entry.label.to_string())).collect::<Vec<_>>();
        let listed = [(String::new(), "System default".to_string()), ("usb".into(), "USB microphone".into())];
        assert_eq!(said(mic_entries(&connected, "")), listed);
        assert_eq!(said(mic_entries(&connected, "usb")), listed);
        let unplugged = mic_entries(&connected, "gone");
        assert_eq!(
            (unplugged[2].value.as_ref(), unplugged[2].label.as_ref(), unplugged[2].detail.as_ref()),
            ("gone", "Disconnected microphone", "The system default is used meanwhile")
        );
        assert_eq!(said(mic_entries(&[], "")), [(String::new(), "System default".to_string())]);
    }

    #[test]
    fn binds_its_shortcut_as_an_action_with_no_popup() {
        let [command] = META.commands else { panic!("one command") };
        assert_eq!((command.id, command.shortcut, command.surface), ("toggle", Some("Ctrl+Alt+KeyD"), Surface::Action));
        assert_eq!((META.glance, META.tab), (true, true));
    }
}
