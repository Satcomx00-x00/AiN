//! Talks to an agent harness the user runs (Claude Code, Codex, OpenCode, Gemini CLI) over ACP: the
//! tab shows the conversation and the card that asks for a yes, the pill what the harness is
//! doing. Typing happens in the popup (`surfaces::cockpit`), which draws the same conversation.
//! Settings lists the harnesses, the MCP servers every harness gets and the tools allowed for good.

use std::mem::discriminant;

use ain_core::{
    features::cockpit::{self as backend, Ask, Command as Talk, Confirm, Entry, Harness, Phase, ToolStatus, View, Voice},
    popup::Surface,
    settings,
};
use gpui_kit::{
    AnyElement, App, AppContext, BorrowAppContext, Context, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    component::{ActiveTheme, Sizable, button::Button, h_flex, switch::Switch, v_flex},
    div,
    prelude::FluentBuilder,
    px,
};
use serde::Serialize;
use serde_json::Value;

use super::{
    dictation::{ENGINE, REMOTE_MODEL, SHOW_PROBLEM_MS, chip, now_ms},
    speech_settings::{Capability, Engine, Own, caption, in_background, note, panel, section},
};
use crate::{
    app::{self, Ain},
    config::Settings,
    options::{Field, Kind, listed, typed_list},
    panel::{BUTTON, PanelBody, PanelCx, Wish, button, wish},
    settings::controls::{Edit, TextBox},
    surfaces::overview::model::{self, Mood},
    ui::{self, Look, faded},
    widget::{self, Command, Glance, Mark, Meta, Tick, Tone, Widget, mount},
};

const QUIET: &str = r#"<circle cx="8" cy="8" r="5.5"/>"#;
const WORKING: &str = r#"<path d="M13.5 8A5.5 5.5 0 1 1 8 2.5"/>"#;
const ASKING: &str = r#"<path d="M8 2.25 14.25 13H1.75z"/><path d="M8 6.5v3M8 11.25v.01"/>"#;
const WRONG: &str = r#"<circle cx="8" cy="8" r="5.5"/><path d="M5.75 5.75l4.5 4.5M10.25 5.75l-4.5 4.5"/>"#;

/// Tool names that need a click, as the backend's default (`policy::KEYWORDS`).
pub const KEYWORDS: &[&str] = backend::KEYWORDS;

/// Its own engine: dictation's speech model, on this computer.
const DICTATION_MODEL: Own = Own { label: "On this computer", detail: "Dictation's speech model; nothing leaves the computer" };

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    overview: Some("agent"),
    options: &[
        Field::new(
            "harness",
            "Harness",
            Kind::Choice {
                default: "",
                choices: &[
                    ("", "The first one installed"),
                    ("claude", "Claude Code"),
                    ("codex", "Codex"),
                    ("opencode", "OpenCode"),
                    ("gemini", "Gemini CLI"),
                ],
            },
        ),
        Field::new("folder", "Working folder", Kind::Folder { placeholder: "~/AiN/cockpit" })
            .hint("Where the harness works and keeps its files."),
        Field::new("autoRead", "Let it read without asking", Kind::Toggle(true))
            .hint("Reading, searching and fetching run alone; changes always wait for your yes."),
        // Drawn by the panel, which shows the backend's own words until the user changes them.
        Field::new("keywords", "Ask for a click when a tool's name has", Kind::List { placeholder: "send" })
            .hint("Other changes take a yes, spoken or clicked.")
            .in_panel(),
        Field::new("remember", "Keep conversations", Kind::Toggle(true))
            .hint("Kept on this computer so that one comes back after a restart and can be taken up again from the chat."),
        Field::new("speakReplies", "Read replies aloud when you spoke", Kind::Toggle(true))
            .hint("With Read aloud's voice. Talking or typing stops it."),
        // The MCP servers every harness gets, as JSON (the backend's `mcp::Spec`), edited in the panel.
        Field::new("mcp", "MCP servers", Kind::Text { default: "", placeholder: "", multiline: false }).in_panel(),
        // `harness:tool`, added by a card's Always, removed in the panel.
        Field::new("always", "Always allowed", Kind::List { placeholder: "" }).in_panel(),
        ENGINE,
        REMOTE_MODEL,
    ],
    commands: &[
        Command {
            id: "ask",
            label: "Ask the cockpit",
            description: "Tell your agent harness what to do.",
            shortcut: Some("Ctrl+Alt+KeyK"),
            surface: Surface::Popup,
        },
        Command {
            id: "talk",
            label: "Talk to the cockpit",
            description: "Hold, say what to do, let go. Also answers a card with oui or non; pressed while it works, stops it.",
            shortcut: Some("Ctrl+Alt+KeyJ"),
            surface: Surface::Action,
        },
    ],
    settings_panel: Some(|window, cx| cx.new(|cx| Panel::new(window, cx)).into()),
    ..Meta::new(
        "cockpit",
        "Cockpit",
        "Tell Claude Code, Codex or OpenCode what to do, typed or spoken; changes wait for your yes.",
        ICON,
        |cx| mount(cx, Cockpit::new),
    )
};

pub(crate) const ICON: &str = r#"<circle cx="8" cy="8" r="5.75"/><path d="M8 4.25V8l2.5 1.5"/><path d="M2.25 8h1.5M12.25 8h1.5"/>"#;

/// The shortcuts the page names: the popup's, to type, and the one held to talk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    pub ask: &'static str,
    pub talk: &'static str,
}

/// The commands' default shortcuts, as the page names them.
pub const KEYS: Keys = Keys { ask: "Ctrl+Alt+K", talk: "Ctrl+Alt+J" };

/// Whether the harness is at work: nothing new is asked meanwhile.
pub fn busy(view: &View) -> bool {
    matches!(view.phase, Phase::Starting | Phase::Thinking | Phase::Asking { .. })
}

/// How long until `ask` is refused, in whole seconds, never below 0.
pub fn seconds_left(ask: &Ask, now: u64) -> u64 {
    ((ask.deadline - now as f64) / 1000.0).ceil().max(0.0) as u64
}

/// The pill: listening while the talk shortcut is held, else what the harness is doing. A voice
/// problem shows until `late`, a few seconds on.
pub fn cockpit_glance(phase: &Phase, voice: &Voice, late: bool) -> Option<Glance> {
    let alert = |text: &'static str, wide| Some(Glance { tone: Some(Tone::Alert), wide, ..Glance::text(text) });
    match voice {
        Voice::Listening { level } => {
            return Some(Glance { mark: Some(Mark::Rec), level: Some(*level), wide: true, ..Glance::text("Listening…") });
        }
        Voice::Transcribing => return Some(Glance { mark: Some(Mark::Eq), ..Glance::text("Hearing you…") }),
        Voice::NeedsModel if !late => return alert("Get the model first", true),
        Voice::Error { .. } if !late => return alert("Didn't hear you", false),
        Voice::NeedsModel | Voice::Error { .. } | Voice::Off | Voice::Unanswered { .. } => {}
    }
    match phase {
        Phase::Starting => Some(Glance { mark: Some(Mark::Eq), ..Glance::text("Starting…") }),
        Phase::Thinking => Some(Glance { mark: Some(Mark::Eq), ..Glance::text("Working…") }),
        Phase::Asking { .. } => alert("Needs your yes", true),
        Phase::Missing { harness, .. } => Some(Glance { tone: Some(Tone::Alert), ..Glance::text(format!("Install {harness}")) }),
        Phase::Failed { .. } => alert("Cockpit stopped", false),
        Phase::Idle => None,
    }
}

/// What was heard and left the card waiting, and why.
fn unanswered(heard: &str, phase: &Phase) -> String {
    let why = match phase {
        Phase::Asking { ask } if ask.confirm == Confirm::Click => "this one takes a click.",
        Phase::Asking { .. } => "say oui or non, or click.",
        _ => "it was still working.",
    };
    format!("Heard “{heard}”: {why}")
}

/// The tallest the conversation gets in the tab, in px: past it, it scrolls.
const LINES: f32 = 180.0;

/// The line above the conversation.
pub fn status_text(phase: &Phase, keys: Keys, voice: &Voice) -> String {
    match voice {
        Voice::Listening { .. } => return "Listening… let go when you're done.".into(),
        Voice::Transcribing => return "Writing down what you said…".into(),
        Voice::NeedsModel => {
            return "Download a speech model in Dictation's settings, or pick an AI provider in the cockpit's settings.".into();
        }
        Voice::Error { message } => return message.clone(),
        Voice::Unanswered { heard } => return unanswered(heard, phase),
        Voice::Off => {}
    }
    match phase {
        Phase::Idle => format!("Press {} to type, or hold {} and say what to do.", keys.ask, keys.talk),
        Phase::Starting => "Starting the harness…".into(),
        Phase::Thinking => "Working on it…".into(),
        Phase::Asking { ask } if ask.confirm == Confirm::Click => "This one sends, deletes or is unknown: click to allow it.".into(),
        Phase::Asking { .. } => "Allow this change? Say oui or non, or click.".into(),
        Phase::Missing { harness, install } => format!("{harness} isn't installed. Run: {install}"),
        Phase::Failed { message } => message.clone(),
    }
}

/// A tool call's line: how far it is, then what it does.
pub fn tool_line(title: &str, status: ToolStatus) -> String {
    let mark = match status {
        ToolStatus::Pending => "○",
        ToolStatus::Running => "◐",
        ToolStatus::Done => "✓",
        ToolStatus::Failed => "✕",
    };
    format!("{mark} {}", if title.is_empty() { "Tool" } else { title })
}

/// The card's second line: the tool's kind, and the time left to answer.
pub fn kind_line(ask: &Ask, now: u64) -> String {
    format!("{} · {} s", ask.kind, seconds_left(ask, now))
}

/// The card's title.
pub fn ask_title(ask: &Ask) -> &str {
    if ask.title.is_empty() { "A tool" } else { &ask.title }
}

/// Settings: a harness, installed or how to install it.
pub fn harness_line(harness: &Harness) -> String {
    if harness.installed { "installed".into() } else { format!("not installed: {}", harness.install) }
}

fn report(what: &str, result: ain_core::Res<()>) {
    if let Err(e) = result {
        eprintln!("ain: cockpit: {what}: {e}");
    }
}

/// Allows or refuses the tool call waiting under `id`.
pub(crate) fn answer(cx: &mut App, id: u32, allow: bool) {
    report("couldn't answer", cx.global::<Ain>().services.cockpit.answer(id, allow));
}

/// Allows the tool call waiting under `id`, and that tool from now on.
pub(crate) fn always(cx: &mut App, id: u32) {
    let services = cx.global::<Ain>().services.clone();
    report("couldn't allow for good", services.cockpit.always(id));
    // The backend wrote the tool into the settings itself: the app takes them in, or its next
    // save would forget it.
    let saved = Settings::parse(&settings::current(&services.core));
    cx.update_global::<Ain, _>(|ain, _| ain.apply(saved));
}

fn entry_node(entry: &Entry, look: &Look) -> Div {
    let line = || div().flex_none().text_size(px(12.5)).line_height(px(17.5));
    match entry {
        Entry::User { text } => line().self_end().opacity(0.7).child(SharedString::from(text.clone())),
        Entry::Agent { text } => line().child(SharedString::from(text.clone())),
        Entry::Note { text } => line().text_size(px(11.5)).opacity(0.65).child(SharedString::from(text.clone())),
        Entry::Tool { title, status, .. } => line()
            .text_size(px(11.5))
            .opacity(0.75)
            .when(*status == ToolStatus::Failed, |tool| tool.text_color(look.hot))
            .child(SharedString::from(tool_line(title, *status))),
        Entry::Plan { steps } => line().flex().flex_col().pl(px(6.0)).children(steps.iter().enumerate().map(|(at, step)| {
            div().when(step.done, |line| line.line_through().opacity(0.55)).child(SharedString::from(format!("{}. {}", at + 1, step.text)))
        })),
    }
}

/// The card asking for a yes: what the tool does, Allow, Refuse, and the time left; Always when
/// the tool may be allowed for good (never a send or a delete).
fn ask_card(ask: &Ask, now: u64, look: &Look) -> Div {
    let id = ask.id;
    let for_good = ask.name.is_some().then(|| chip("always", "Always", false, look).on_click(move |_, _, cx| always(cx, id)));
    div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .gap_x(px(8.0))
        .gap_y(px(6.0))
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .bg(faded(0xff9f0a, 0.14))
        .child(div().w_full().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(ask_title(ask).to_string())))
        .child(div().flex_1().text_size(px(11.0)).opacity(0.7).child(SharedString::from(kind_line(ask, now))))
        .child(chip("allow", "Allow", true, look).on_click(move |_, _, cx| answer(cx, id, true)))
        .child(chip("refuse", "Refuse", false, look).on_click(move |_, _, cx| answer(cx, id, false)))
        .children(for_good)
}

/// The conversation, its card and its status, drawn again from each view; `list` keeps the
/// conversation's place. It is as tall as what was said, up to `tallest`; with none, it fills its room.
pub(crate) fn conversation(view: &View, now: u64, list: &ScrollHandle, tallest: Option<f32>, look: &Look) -> Div {
    let status = div().flex_none().text_size(px(12.0)).line_height(px(16.5)).text_color(look.muted).child(SharedString::from(status_text(
        &view.phase,
        KEYS,
        &view.voice,
    )));
    let lines = div()
        .id("cockpit-lines")
        .map(|lines| match tallest {
            Some(tallest) => lines.max_h(px(tallest)),
            None => lines.flex_1().min_h_0(),
        })
        .flex()
        .flex_col()
        .gap(px(6.0))
        .overflow_y_scroll()
        .track_scroll(list)
        .children(view.entries.iter().map(|entry| entry_node(entry, look)));
    let card = if let Phase::Asking { ask } = &view.phase { Some(ask_card(ask, now, look)) } else { None };
    let all = div().flex().flex_col().gap(px(8.0)).child(status).child(lines).children(card);
    if tallest.is_some() { all } else { all.flex_1().min_h_0() }
}

/// Takes `next` as the conversation to show; the list follows what is new down to its end.
pub(crate) fn take_view(view: &mut View, next: View, list: &ScrollHandle) {
    if next.entries != view.entries {
        list.scroll_to_bottom();
    }
    *view = next;
}

pub struct Cockpit {
    view: View,
    /// When the voice state last changed, in Unix milliseconds: its problems leave the pill after a moment.
    since: u64,
    list: ScrollHandle,
}

impl Cockpit {
    fn new(cx: &mut Context<Self>) -> Self {
        widget::follow::<backend::ViewChanged, _>(cx, |cockpit, event, cx| {
            cockpit.take(event.0, now_ms());
            cx.notify();
        });
        Self { view: cx.global::<Ain>().services.cockpit.state(), since: 0, list: ScrollHandle::new() }
    }

    fn take(&mut self, next: View, now: u64) {
        if discriminant(&next.voice) != discriminant(&self.view.voice) {
            self.since = now;
        }
        take_view(&mut self.view, next, &self.list);
    }

    /// What the pill says at `now`.
    fn pill(&self, now: u64) -> Option<Glance> {
        cockpit_glance(&self.view.phase, &self.view.voice, now.saturating_sub(self.since) >= SHOW_PROBLEM_MS)
    }
}

impl Widget for Cockpit {
    fn glance(&self, now: u64, _: &App) -> Option<Glance> {
        self.pill(now)
    }

    fn tick(&mut self, tick: Tick, cx: &mut Context<Self>) {
        // The card's countdown.
        if tick.visible && matches!(self.view.phase, Phase::Asking { .. }) {
            cx.notify();
        }
    }

    /// Where the agent stands, and the one thing to do about it: stop it, answer it, or ask it
    /// something. With the chat on the screen the panel only says how things stand.
    fn panel(&mut self, panel: &mut PanelCx, cx: &mut Context<Self>) -> Option<PanelBody> {
        let look = panel.look;
        let (name, line, mood) = model::agent_line(&self.view);
        let (icon, tint) = match mood {
            Mood::Quiet => (QUIET, look.muted),
            Mood::Working => (WORKING, look.accent),
            Mood::Asking => (ASKING, look.warn),
            Mood::Wrong => (WRONG, look.hot),
        };
        let status = div()
            .h(px(40.0))
            .flex()
            .items_start()
            .gap(px(10.0))
            .child(div().pt(px(2.0)).child(ui::icon(icon).size(px(18.0)).text_color(tint)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(name)))
                    .child(div().line_clamp(1).text_size(px(12.0)).text_color(look.muted).child(SharedString::from(line))),
            );
        let action = match &self.view.phase {
            _ if panel.chat => None,
            Phase::Asking { .. } => Some(
                button("agent-review", "Review the request", true, panel.focus("agent-review", cx), look)
                    .on_click(cx.listener(|_, _, _, cx| wish(cx, Wish::Review))),
            ),
            Phase::Starting | Phase::Thinking => {
                Some(button("agent-stop", "Stop", false, panel.focus("agent-stop", cx), look).on_click(cx.listener(|_, _, _, cx| {
                    report("couldn't stop", cx.global::<Ain>().services.cockpit.cancel());
                })))
            }
            _ => Some(
                button("agent-ask", "Ask the agent", false, panel.focus("agent-ask", cx), look)
                    .aria_keyshortcuts("C")
                    .on_click(cx.listener(|_, _, _, cx| wish(cx, Wish::Ask))),
            ),
        };
        let height = if action.is_some() { 40.0 + 12.0 + BUTTON } else { 40.0 };
        let body = div().flex().flex_col().gap(px(12.0)).child(status).children(action.map(|action| div().flex().child(action)));
        Some(PanelBody { height, state: None, action: None, content: body.into_any_element() })
    }
}

impl Render for Cockpit {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let listening = matches!(self.view.voice, Voice::Listening { .. });
        let speak = chip("talk", if listening { "Done" } else { "Talk" }, true, &look)
            .on_click(|_, _, cx| report("couldn't listen", cx.global::<Ain>().services.cockpit.talk(Talk::Toggle)));
        let stop = busy(&self.view).then(|| {
            chip("stop", "Stop", false, &look).on_click(|_, _, cx| report("couldn't stop", cx.global::<Ain>().services.cockpit.cancel()))
        });
        let fresh = (!self.view.entries.is_empty()).then(|| {
            chip("new", "New", false, &look)
                .on_click(|_, _, cx| report("couldn't start afresh", cx.global::<Ain>().services.cockpit.reset()))
        });
        let head = div().flex().flex_none().items_center().gap(px(8.0)).child(speak).children(stop).children(fresh);
        div().flex().flex_col().gap(px(8.0)).child(head).child(conversation(&self.view, now_ms(), &self.list, Some(LINES), &look))
    }
}

/// One MCP server, as the backend reads it (`mcp::Spec`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Server {
    pub name: String,
    /// A command line, or an `http(s)://` URL.
    pub target: String,
    /// `NAME=value`: environment for a command, headers for a URL.
    pub vars: Vec<String>,
    /// Names of the variables kept in the credential store.
    pub secrets: Vec<String>,
    pub on: bool,
}

/// The saved list; none when it's empty or unreadable.
pub fn read_servers(raw: Option<&Value>) -> Vec<Server> {
    let raw = raw.and_then(Value::as_str).map(str::trim).filter(|raw| !raw.is_empty()).unwrap_or("[]");
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(raw) else { return Vec::new() };
    let text = |x: &Value, key: &str| x.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let strings = |x: &Value, key: &str| -> Vec<String> {
        x.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
    };
    list.iter()
        .filter(|x| x.is_object())
        .map(|x| Server {
            name: text(x, "name"),
            target: text(x, "target"),
            vars: strings(x, "vars"),
            secrets: strings(x, "secrets"),
            on: x.get("on") != Some(&Value::Bool(false)),
        })
        .collect()
}

/// The list as it is saved: JSON, or nothing for no server.
pub fn saved_servers(servers: &[Server]) -> String {
    if servers.is_empty() { String::new() } else { serde_json::to_string(servers).unwrap_or_default() }
}

/// What's wrong with `servers`, or `None` when the backend can start them.
pub fn servers_problem(servers: &[Server]) -> Option<String> {
    let mut seen: Vec<&str> = Vec::new();
    for s in servers {
        let who = format!("“{}”", if s.name.is_empty() { "unnamed" } else { &s.name });
        if !backend::valid_name(&s.name) {
            return Some(format!("{who}: a name is up to 24 lowercase letters, digits and -."));
        }
        if seen.contains(&s.name.as_str()) {
            return Some(format!("{who} is there twice."));
        }
        seen.push(&s.name);
        if s.target.trim().is_empty() {
            return Some(format!("{who} needs a command or a URL."));
        }
        if s.target.matches('"').count() % 2 == 1 {
            return Some(format!("{who}: a quote isn't closed."));
        }
        for line in &s.vars {
            if !line.split_once('=').is_some_and(|(name, _)| backend::valid_var(name.trim())) {
                return Some(format!("{who}: “{line}” isn't NAME=value."));
            }
        }
        if let Some(bad) = s.secrets.iter().find(|name| !backend::valid_var(name)) {
            return Some(format!("{who}: “{bad}” isn't a variable name."));
        }
    }
    None
}

/// The variables typed, one a line.
fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect()
}

/// The secret names typed, between spaces or commas, each once.
fn names(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in text.split(|c: char| c.is_whitespace() || c == ',').filter(|name| !name.is_empty()) {
        if !out.iter().any(|known| known == name) {
            out.push(name.to_string());
        }
    }
    out
}

/// A tool allowed for good, as Settings names it: the tool, then its harness.
pub fn always_parts(entry: &str) -> (&str, &str) {
    let (harness, tool) = entry.split_once(':').unwrap_or((entry, ""));
    (if tool.is_empty() { entry } else { tool }, harness)
}

/// The words that make a tool call click-only, as Settings shows them: the saved ones, else the backend's.
pub fn keywords_shown(stored: Option<&Value>) -> Vec<String> {
    match stored {
        Some(stored) if stored.is_array() => listed(Some(stored)),
        _ => KEYWORDS.iter().map(|word| word.to_string()).collect(),
    }
}

/// What a secret's box says of the credential store.
fn secret_state(saved: Option<bool>) -> &'static str {
    match saved {
        Some(true) => "Saved: type to replace",
        Some(false) => "Not set",
        None => "…",
    }
}

/// A part of a server typed in a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Name,
    Target,
    Vars,
    Secrets,
}

struct SecretBox {
    name: String,
    typed: TextBox,
    /// Whether the credential store holds it; `None` until the store said.
    saved: Option<bool>,
}

/// One server of the editor, with its boxes.
struct ServerRow {
    /// Names the row to its boxes, whatever is typed in them.
    id: usize,
    server: Server,
    name: TextBox,
    target: TextBox,
    vars: TextBox,
    secret_names: TextBox,
    secrets: Vec<SecretBox>,
}

/// The cockpit's part of its Settings page: the harnesses found, the words that ask for a click,
/// the MCP servers, the tools allowed for good, and what turns speech into text.
struct Panel {
    /// The harnesses and whether each is installed; `None` while looking.
    harnesses: Option<Vec<Harness>>,
    keywords: TextBox,
    rows: Vec<ServerRow>,
    next_row: usize,
    /// The server list as last saved or read: another value in the settings came from elsewhere.
    saved: String,
    problem: String,
    engine: Entity<Engine>,
    _settings: Subscription,
}

impl Panel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let keywords = TextBox::area(&Self::keywords(cx).join("\n"), "send", window, cx, |_, edit, text, _, cx| {
            let list = typed_list(text);
            if edit == Edit::Done && list != Self::keywords(cx) {
                app::save(cx, |settings| settings.set_option(META.id, "keywords", list.into()));
            }
        });
        let mut panel = Self {
            harnesses: None,
            keywords,
            rows: Vec::new(),
            next_row: 0,
            saved: String::new(),
            problem: String::new(),
            engine: cx.new(|cx| Engine::new(META.id, Capability::Stt, DICTATION_MODEL, window, cx)),
            _settings: cx.observe_global_in::<Ain>(window, |panel, window, cx| {
                panel.sync(window, cx);
                cx.notify();
            }),
        };
        panel.load(window, cx);
        // Looking along the PATH reads the disk: off the main thread.
        let looking = cx.background_spawn(async { backend::harnesses() });
        cx.spawn(async move |panel, cx| {
            let found = looking.await;
            _ = panel.update(cx, |panel, cx| {
                panel.harnesses = Some(found);
                cx.notify();
            });
        })
        .detach();
        panel
    }

    fn keywords(cx: &App) -> Vec<String> {
        keywords_shown(cx.global::<Ain>().settings.option(META.id, "keywords"))
    }

    fn stored_servers(cx: &App) -> String {
        cx.global::<Ain>().settings.text(META.id, "mcp").unwrap_or_default().trim().to_string()
    }

    /// Shows the settings as they are now, when they changed somewhere else.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keywords.sync(&Self::keywords(cx).join("\n"), window, cx);
        if Self::stored_servers(cx) != self.saved {
            self.load(window, cx);
        }
    }

    /// Builds the editor from the saved servers.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.saved = Self::stored_servers(cx);
        self.problem.clear();
        self.rows.clear();
        for server in read_servers(cx.global::<Ain>().settings.option(META.id, "mcp")) {
            self.add(server, window, cx);
        }
    }

    fn add(&mut self, server: Server, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_row;
        self.next_row += 1;
        let line = |part: Part, value: &str, placeholder: &str, window: &mut Window, cx: &mut Context<Self>| {
            TextBox::line(value, placeholder, false, window, cx, move |panel, edit, text, window, cx| {
                if edit == Edit::Done {
                    panel.edited(id, part, text, window, cx);
                }
            })
        };
        let vars = TextBox::area(
            &server.vars.join("\n"),
            "NAME=value, one a line",
            window,
            cx,
            move |panel: &mut Self, edit, text, window, cx| {
                if edit == Edit::Done {
                    panel.edited(id, Part::Vars, text, window, cx);
                }
            },
        );
        let row = ServerRow {
            id,
            name: line(Part::Name, &server.name, "calendar", window, cx),
            target: line(Part::Target, &server.target, "npx -y some-mcp-server, or https://…", window, cx),
            vars,
            secret_names: line(Part::Secrets, &server.secrets.join(", "), "Secret names, e.g. API_KEY", window, cx),
            secrets: Vec::new(),
            server,
        };
        self.rows.push(row);
        self.list_secrets(id, window, cx);
    }

    fn row(&mut self, id: usize) -> Option<&mut ServerRow> {
        self.rows.iter_mut().find(|row| row.id == id)
    }

    /// Takes what was typed in a box, saving the list when that changed it.
    fn edited(&mut self, id: usize, part: Part, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.row(id) else { return };
        let server = &mut row.server;
        let changed = match part {
            Part::Name => std::mem::replace(&mut server.name, text.trim().to_string()) != server.name,
            Part::Target => std::mem::replace(&mut server.target, text.trim().to_string()) != server.target,
            Part::Vars => std::mem::replace(&mut server.vars, lines(text)) != server.vars,
            Part::Secrets => std::mem::replace(&mut server.secrets, names(text)) != server.secrets,
        };
        if !changed {
            return;
        }
        // The secrets' boxes are named after the server and its secret names.
        if matches!(part, Part::Name | Part::Secrets) {
            self.list_secrets(id, window, cx);
        }
        self.save(cx);
    }

    /// Saves the servers once the backend can start them; until then, says what is wrong.
    fn save(&mut self, cx: &mut Context<Self>) {
        let servers: Vec<Server> = self.rows.iter().map(|row| row.server.clone()).collect();
        self.problem = servers_problem(&servers).unwrap_or_default();
        if self.problem.is_empty() {
            let raw = saved_servers(&servers);
            self.saved.clone_from(&raw);
            app::save(cx, |settings| settings.set_option(META.id, "mcp", raw.into()));
        }
        cx.notify();
    }

    /// Makes a box for each of a server's secrets, and asks the credential store which are saved.
    fn list_secrets(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(names) = self.row(id).map(|row| row.server.secrets.clone()) else { return };
        let boxes = names
            .into_iter()
            .map(|name| {
                let secret = name.clone();
                let typed = TextBox::line("", "", true, window, cx, move |panel: &mut Self, edit, text, window, cx| {
                    if edit == Edit::Done && !text.is_empty() {
                        panel.save_secret(id, &secret, text.to_string(), window, cx);
                    }
                });
                SecretBox { name, typed, saved: None }
            })
            .collect();
        if let Some(row) = self.row(id) {
            row.secrets = boxes;
        }
        self.ask_secrets(id, cx);
    }

    /// Asks the credential store which of a server's secrets are saved. It can wait on the
    /// system: off the main thread.
    fn ask_secrets(&mut self, id: usize, cx: &mut Context<Self>) {
        let Some(row) = self.row(id) else { return };
        let server = row.server.name.clone();
        let keys: Vec<String> = row.secrets.iter().map(|secret| backend::secret_key(&server, &secret.name)).collect();
        if keys.is_empty() || !backend::valid_name(&server) {
            return;
        }
        let asked = cx.background_spawn(async move { backend::mcp_secrets(&keys) });
        cx.spawn(async move |panel, cx| {
            // Unreadable, the store can't say a secret is missing: nothing is claimed either way.
            let Ok(saved) = asked.await else { return };
            _ = panel.update(cx, |panel, cx| {
                // The server may have been renamed meanwhile: its boxes then asked again.
                if let Some(row) = panel.row(id).filter(|row| row.server.name == server) {
                    for (secret, saved) in row.secrets.iter_mut().zip(saved) {
                        secret.saved = Some(saved);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Saves a secret in the credential store, never in the settings, and empties its box.
    fn save_secret(&mut self, id: usize, name: &str, value: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.row(id) else { return };
        let key = backend::secret_key(&row.server.name, name);
        if let Some(secret) = row.secrets.iter().find(|secret| secret.name == name) {
            secret.typed.set("", window, cx);
        }
        let cockpit = cx.global::<Ain>().services.cockpit.clone();
        let written = cx.background_spawn(async move { cockpit.set_mcp_secret(&key, &value) });
        let name = name.to_string();
        cx.spawn(async move |panel, cx| {
            let written = written.await;
            _ = panel.update(cx, |panel, cx| match written {
                Ok(()) => panel.ask_secrets(id, cx),
                Err(_) => {
                    panel.problem = format!("Couldn't save {name}.");
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Removes a server with its secrets.
    fn remove(&mut self, id: usize, cx: &mut Context<Self>) {
        let Some(at) = self.rows.iter().position(|row| row.id == id) else { return };
        let server = self.rows.remove(at).server;
        let cockpit = cx.global::<Ain>().services.cockpit.clone();
        in_background(cx, "cockpit: couldn't remove a server's secrets", move || {
            server.secrets.iter().try_for_each(|name| cockpit.set_mcp_secret(&backend::secret_key(&server.name, name), ""))
        });
        self.save(cx);
    }

    fn server_row(&self, row: &ServerRow, cx: &mut Context<Self>) -> AnyElement {
        let id = row.id;
        let on = Switch::new(("mcp-on", id)).checked(row.server.on).on_click(cx.listener(move |panel, on: &bool, _, cx| {
            if let Some(row) = panel.row(id) {
                row.server.on = *on;
                panel.save(cx);
            }
        }));
        let remove =
            Button::new(("mcp-remove", id)).label("Remove").small().on_click(cx.listener(move |panel, _, _, cx| panel.remove(id, cx)));
        let secrets = row.secrets.iter().map(|secret| {
            h_flex()
                .items_center()
                .gap_2()
                .child(div().w(px(150.0)).flex_none().text_sm().truncate().child(SharedString::from(secret.name.clone())))
                .child(secret.typed.render_masked().flex_1())
                .child(div().w(px(150.0)).flex_none().child(note(secret_state(secret.saved), cx)))
        });
        v_flex()
            .gap_2()
            .px_4()
            .py_3()
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(on)
                    .child(row.name.render(150.0))
                    .child(row.target.render_wide().flex_1())
                    .child(remove),
            )
            .child(row.vars.render_wide())
            .child(row.secret_names.render_wide())
            .children(secrets)
            .into_any_element()
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let danger = cx.theme().danger;
        let line = |row: Div| row.px_4().py_3().into_any_element();

        let harnesses = match &self.harnesses {
            None => vec![line(note("Looking for harnesses…", cx))],
            Some(found) => found
                .iter()
                .map(|harness| {
                    line(
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_none()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(SharedString::from(harness.label.clone())),
                            )
                            .child(note(harness_line(harness), cx).flex_1().min_w_0()),
                    )
                })
                .collect(),
        };

        let keywords = v_flex()
            .gap_2()
            .px_4()
            .py_3()
            .child(caption("Ask for a click when a tool's name has", "Other changes take a yes, spoken or clicked. One word a line.", cx))
            .child(self.keywords.render_wide())
            .into_any_element();

        let mut servers = vec![line(note(
            "Every harness gets these, on top of its own: a command runs here, a URL is reached over HTTP. Secrets stay in the system's credential store.",
            cx,
        ))];
        servers.extend(self.rows.iter().map(|row| self.server_row(row, cx)));
        let add = Button::new("mcp-add").label("Add a server").small().on_click(cx.listener(|panel, _, window, cx| {
            panel.add(Server { on: true, ..Server::default() }, window, cx);
            cx.notify();
        }));
        servers.push(line(
            h_flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(div().flex_1().min_w_0().text_xs().text_color(danger).child(SharedString::from(self.problem.clone())))
                .child(add),
        ));

        let allowed = listed(cx.global::<Ain>().settings.option(META.id, "always"));
        let always = if allowed.is_empty() {
            vec![line(note("None: a card's Always adds its tool here.", cx))]
        } else {
            allowed
                .iter()
                .enumerate()
                .map(|(at, entry)| {
                    let (tool, harness) = always_parts(entry);
                    let rest: Vec<String> = allowed.iter().filter(|other| *other != entry).cloned().collect();
                    let forget = Button::new(("always-forget", at)).label("Ask again").small().on_click(move |_, _, cx| {
                        let rest = rest.clone();
                        app::save(cx, |settings| settings.set_option(META.id, "always", rest.into()));
                    });
                    line(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .gap_1p5()
                                    .text_sm()
                                    .child(div().font_weight(FontWeight::MEDIUM).truncate().child(SharedString::from(tool.to_string())))
                                    .child(note(format!("in {harness}"), cx)),
                            )
                            .child(forget),
                    )
                })
                .collect()
        };

        panel()
            .child(section("Harnesses", harnesses, cx))
            .child(section("Asking", vec![keywords], cx))
            .child(section("MCP servers", servers, cx))
            .child(section("Always allowed", always, cx))
            .child(self.engine.clone())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn ask() -> Ask {
        Ask { id: 7, title: "create_event".into(), name: None, kind: "edit".into(), confirm: Confirm::VoiceOrClick, deadline: 30_000.0 }
    }

    fn click() -> Ask {
        Ask { confirm: Confirm::Click, ..ask() }
    }

    fn view(phase: Phase, entries: Vec<Entry>, voice: Voice) -> View {
        View { phase, entries, harness: Some("claude".into()), voice, ..View::default() }
    }

    fn alert(text: &'static str, wide: bool) -> Option<Glance> {
        Some(Glance { tone: Some(Tone::Alert), wide, ..Glance::text(text) })
    }

    fn mounted() -> Cockpit {
        Cockpit { view: view(Phase::Idle, Vec::new(), Voice::Off), since: 0, list: ScrollHandle::new() }
    }

    #[test]
    fn names_every_phase_on_the_pill_and_above_the_conversation() {
        let phases = [
            Phase::Idle,
            Phase::Starting,
            Phase::Thinking,
            Phase::Asking { ask: ask() },
            Phase::Asking { ask: click() },
            Phase::Missing { harness: "Codex".into(), install: "npm i -g codex-acp".into() },
            Phase::Failed { message: "Codex stopped".into() },
        ];
        let said: Vec<Option<String>> =
            phases.iter().map(|phase| cockpit_glance(phase, &Voice::Off, false).map(|glance| glance.text.to_string())).collect();
        let pill = [
            None,
            Some("Starting…"),
            Some("Working…"),
            Some("Needs your yes"),
            Some("Needs your yes"),
            Some("Install Codex"),
            Some("Cockpit stopped"),
        ];
        assert_eq!(said, pill.map(|text| text.map(str::to_string)));
        assert_eq!(
            phases.iter().map(|phase| status_text(phase, KEYS, &Voice::Off)).collect::<Vec<_>>(),
            [
                "Press Ctrl+Alt+K to type, or hold Ctrl+Alt+J and say what to do.",
                "Starting the harness…",
                "Working on it…",
                "Allow this change? Say oui or non, or click.",
                "This one sends, deletes or is unknown: click to allow it.",
                "Codex isn't installed. Run: npm i -g codex-acp",
                "Codex stopped",
            ]
        );
        assert_eq!(cockpit_glance(&phases[1], &Voice::Off, false), Some(Glance { mark: Some(Mark::Eq), ..Glance::text("Starting…") }));
        assert_eq!(cockpit_glance(&phases[3], &Voice::Off, false), alert("Needs your yes", true));
        assert_eq!(cockpit_glance(&phases[5], &Voice::Off, false), alert("Install Codex", false));
    }

    #[test]
    fn shows_the_talk_shortcut_before_the_harness_on_the_pill_and_above_the_conversation() {
        let voices = [
            Voice::Listening { level: 0.5 },
            Voice::Listening { level: 0.0 },
            Voice::Transcribing,
            Voice::NeedsModel,
            Voice::Error { message: "No microphone found".into() },
            Voice::Unanswered { heard: "peut-être".into() },
        ];
        let listening = |level| Some(Glance { mark: Some(Mark::Rec), level: Some(level), wide: true, ..Glance::text("Listening…") });
        assert_eq!(
            voices.iter().map(|voice| cockpit_glance(&Phase::Idle, voice, false)).collect::<Vec<_>>(),
            [
                listening(0.5),
                listening(0.0),
                Some(Glance { mark: Some(Mark::Eq), ..Glance::text("Hearing you…") }),
                alert("Get the model first", true),
                alert("Didn't hear you", false),
                None,
            ]
        );
        assert_eq!(voices[3..5].iter().map(|voice| cockpit_glance(&Phase::Idle, voice, true)).collect::<Vec<_>>(), [None, None]);
        assert_eq!(cockpit_glance(&Phase::Thinking, &voices[3], true).map(|glance| glance.text.to_string()).as_deref(), Some("Working…"));
        assert_eq!(
            voices.iter().map(|voice| status_text(&Phase::Thinking, KEYS, voice)).collect::<Vec<_>>(),
            [
                "Listening… let go when you're done.",
                "Listening… let go when you're done.",
                "Writing down what you said…",
                "Download a speech model in Dictation's settings, or pick an AI provider in the cockpit's settings.",
                "No microphone found",
                "Heard “peut-être”: it was still working.",
            ]
        );
        let heard = |heard: &str| Voice::Unanswered { heard: heard.into() };
        assert_eq!(status_text(&Phase::Asking { ask: ask() }, KEYS, &heard("oui mais")), "Heard “oui mais”: say oui or non, or click.");
        assert_eq!(status_text(&Phase::Asking { ask: click() }, KEYS, &heard("oui")), "Heard “oui”: this one takes a click.");
    }

    #[test]
    fn draws_each_kind_of_tool_call() {
        assert_eq!(tool_line("", ToolStatus::Running), "◐ Tool");
        assert_eq!(tool_line("Create event", ToolStatus::Done), "✓ Create event");
        assert_eq!(tool_line("Create event", ToolStatus::Pending), "○ Create event");
        assert_eq!(tool_line("Create event", ToolStatus::Failed), "✕ Create event");
    }

    #[test]
    fn counts_the_seconds_left_never_below_zero() {
        assert_eq!(seconds_left(&Ask { deadline: 10_500.0, ..ask() }, 0), 11);
        assert_eq!(seconds_left(&Ask { deadline: 0.0, ..ask() }, 5000), 0);
        assert_eq!(kind_line(&Ask { deadline: 20_000.0, ..ask() }, 500), "edit · 20 s");
        assert_eq!(ask_title(&Ask { title: String::new(), ..ask() }), "A tool");
        assert_eq!(ask_title(&ask()), "create_event");
    }

    #[test]
    fn stops_a_task_while_one_runs() {
        let busy_in = |phase| busy(&view(phase, Vec::new(), Voice::Off));
        assert!(busy_in(Phase::Starting) && busy_in(Phase::Thinking) && busy_in(Phase::Asking { ask: ask() }));
        assert!(!busy_in(Phase::Idle) && !busy_in(Phase::Failed { message: "x".into() }));
        assert!(!busy_in(Phase::Missing { harness: "Codex".into(), install: "npm i".into() }));
    }

    #[test]
    fn shows_on_the_pill_and_asks_for_a_yes() {
        let mut cockpit = mounted();
        assert_eq!(cockpit.pill(0), None);
        cockpit.take(view(Phase::Asking { ask: ask() }, vec![Entry::User { text: "add lunch".into() }], Voice::Off), 1000);
        assert_eq!(cockpit.pill(1000), alert("Needs your yes", true));
        cockpit.take(view(Phase::Idle, Vec::new(), Voice::Off), 2000);
        assert_eq!(cockpit.pill(2000), None);
    }

    #[test]
    fn shows_a_voice_problem_on_the_pill_for_a_moment_then_only_in_the_tab() {
        let mut cockpit = mounted();
        let needs_model = || view(Phase::Idle, Vec::new(), Voice::NeedsModel);
        cockpit.take(needs_model(), 10_000);
        assert_eq!(cockpit.pill(10_000), alert("Get the model first", true));
        assert_eq!(cockpit.pill(14_999), alert("Get the model first", true));
        assert_eq!(cockpit.pill(15_000), None);
        // The same problem told again isn't a new one.
        cockpit.take(needs_model(), 16_000);
        assert_eq!(cockpit.pill(16_000), None);
        assert!(status_text(&cockpit.view.phase, KEYS, &cockpit.view.voice).starts_with("Download a speech model"));
        // The level moving while listening doesn't start the moment over either.
        cockpit.take(view(Phase::Idle, Vec::new(), Voice::Listening { level: 0.2 }), 17_000);
        cockpit.take(view(Phase::Idle, Vec::new(), Voice::Listening { level: 0.4 }), 18_000);
        assert_eq!(cockpit.since, 17_000);
    }

    #[test]
    fn lists_the_harnesses_installed_or_how_to_install_them() {
        let harness = |installed| Harness { id: "codex".into(), label: "Codex".into(), installed, install: "npm i -g b".into() };
        assert_eq!(harness_line(&harness(true)), "installed");
        assert_eq!(harness_line(&harness(false)), "not installed: npm i -g b");
    }

    #[test]
    fn is_a_built_in_widget_with_its_shortcuts_and_the_backends_keywords() {
        assert!(crate::widget::CATALOGUE.iter().any(|meta| meta.id == META.id));
        assert_eq!(
            META.commands.iter().map(|command| (command.id, command.shortcut, command.surface)).collect::<Vec<_>>(),
            [("ask", Some("Ctrl+Alt+KeyK"), Surface::Popup), ("talk", Some("Ctrl+Alt+KeyJ"), Surface::Action)]
        );
        assert_eq!((META.glance, META.tab, META.panel_height), (true, true, None));
        let field = |key: &str| META.options.iter().find(|field| field.key == key).copied().unwrap();
        assert_eq!(keywords_shown(None), KEYWORDS);
        assert_eq!(keywords_shown(Some(&json!(["Archive ", ""]))), ["Archive"]);
        assert!(keywords_shown(Some(&json!([]))).is_empty(), "an emptied list stays empty");
        assert_eq!(field("speakReplies").kind, Kind::Toggle(true));
        assert_eq!(field("autoRead").kind, Kind::Toggle(true));
        assert!(matches!(field("harness").kind, Kind::Choice { default: "", choices } if choices.len() == 5));
        assert!(matches!(field("folder").kind, Kind::Folder { placeholder: "~/AiN/cockpit" }));
        for key in ["keywords", "mcp", "always", "engine", "remoteModel"] {
            assert!(field(key).in_panel, "{key}");
        }
        assert!(META.settings_panel.is_some());
    }

    #[test]
    fn offers_every_harness_of_the_backend() {
        let Kind::Choice { choices, .. } = META.options[0].kind else { panic!("a choice") };
        let offered: Vec<(&str, &str)> = choices[1..].to_vec();
        let known: Vec<(String, String)> = backend::harnesses().into_iter().map(|harness| (harness.id, harness.label)).collect();
        assert_eq!(offered, known.iter().map(|(id, label)| (id.as_str(), label.as_str())).collect::<Vec<_>>());
    }

    fn cal() -> Server {
        Server {
            name: "calendar".into(),
            target: "npx -y cal".into(),
            vars: vec!["TZ=Europe/Paris".into()],
            secrets: vec!["TOKEN".into(), "OTHER".into()],
            on: true,
        }
    }

    #[test]
    fn reads_what_was_saved_and_nothing_from_a_broken_list() {
        let raw = json!([cal(), { "name": "x", "target": "y", "on": false }, 3, null]).to_string();
        let bare = Server { name: "x".into(), target: "y".into(), vars: Vec::new(), secrets: Vec::new(), on: false };
        assert_eq!(read_servers(Some(&raw.into())), [cal(), bare]);
        assert!(read_servers(Some(&"{".into())).is_empty());
        assert!(read_servers(Some(&" ".into())).is_empty());
        assert!(read_servers(None).is_empty());
        assert!(read_servers(Some(&json!(3))).is_empty());
        assert!(read_servers(Some(&r#"{"name":"a"}"#.into())).is_empty());
        assert_eq!(read_servers(Some(&r#"[{"vars":"x"}]"#.into())), [Server { on: true, ..Server::default() }]);
        assert_eq!(backend::secret_key("calendar", "TOKEN"), "mcp-calendar-TOKEN");
    }

    #[test]
    fn saves_the_list_as_the_backend_reads_it() {
        assert_eq!(saved_servers(&[]), "");
        assert_eq!(
            saved_servers(&[cal()]),
            r#"[{"name":"calendar","target":"npx -y cal","vars":["TZ=Europe/Paris"],"secrets":["TOKEN","OTHER"],"on":true}]"#
        );
        let off = Server { on: false, ..cal() };
        assert_eq!(read_servers(Some(&saved_servers(std::slice::from_ref(&off)).into())), [off]);
    }

    #[test]
    fn says_what_the_backend_would_refuse() {
        let problem = |server: Server| servers_problem(&[server]).unwrap_or_default();
        assert_eq!(servers_problem(&[cal()]), None);
        assert!(problem(Server { name: "Cal".into(), ..cal() }).contains("lowercase"));
        assert!(problem(Server { name: String::new(), ..cal() }).contains("“unnamed”"));
        assert!(servers_problem(&[cal(), cal()]).unwrap().contains("twice"));
        assert!(problem(Server { target: " ".into(), ..cal() }).contains("command or a URL"));
        assert!(problem(Server { target: r#"node "C:/a b"#.into(), ..cal() }).contains("quote"));
        assert!(problem(Server { vars: vec!["TZ".into()], ..cal() }).contains("NAME=value"));
        assert!(problem(Server { vars: vec!["A B=1".into()], ..cal() }).contains("NAME=value"));
        assert!(problem(Server { secrets: vec!["A B".into()], ..cal() }).contains("variable name"));
    }

    #[test]
    fn reads_the_variables_and_the_secret_names_typed() {
        assert_eq!(lines("TZ=Europe/Paris\n\n  A=1 \r\n"), ["TZ=Europe/Paris", "A=1"]);
        assert_eq!(names("TOKEN, OTHER TOKEN"), ["TOKEN", "OTHER"]);
        assert!(names(" ,\n").is_empty());
        assert_eq!((secret_state(Some(true)), secret_state(Some(false)), secret_state(None)), ("Saved: type to replace", "Not set", "…"));
    }

    #[test]
    fn names_the_tools_always_allowed_and_their_harness() {
        assert_eq!(always_parts("claude:Write"), ("Write", "claude"));
        assert_eq!(always_parts("opencode:mcp__cal:x"), ("mcp__cal:x", "opencode"));
        assert_eq!(always_parts("odd"), ("odd", "odd"));
    }
}
