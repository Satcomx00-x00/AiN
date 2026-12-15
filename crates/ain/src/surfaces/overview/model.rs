//! What the overview shows and how it is laid out, apart from any window: which panels there are,
//! which side each sits on, how tall each is, and the words and numbers they say. Kept pure so it
//! can be tested as it is.

use ain_core::{
    features::{
        cockpit::{Entry, Phase, View},
        transcript::{Line, Phase as Hearing},
    },
    notifications::Notification,
};

/// A panel of the overview. Each one answers to a widget of the island, and shows what that
/// widget knows, in a form that fits a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// A newer version, with the button that installs it: there only while one is out.
    Update,
    Music,
    Volume,
    Clipboard,
    /// The actions reached for most, each with the keys that run it.
    Quick,
    /// The day and the month around it, which the arrows move.
    Today,
    /// What arrived meanwhile, one row for each app.
    Notifications,
    Agent,
    /// What the computer just heard: there only while it listens or has something heard.
    Heard,
    /// The countdown, as a focus session: it can quiet the notifications and pause the music.
    Timer,
    Machine,
    Privacy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Panel {
    /// In the order they go down their column.
    pub const ALL: [Panel; 12] = [
        Self::Update,
        Self::Music,
        Self::Volume,
        Self::Clipboard,
        Self::Quick,
        Self::Today,
        Self::Notifications,
        Self::Agent,
        Self::Heard,
        Self::Timer,
        Self::Machine,
        Self::Privacy,
    ];

    /// What the settings keep to say it is hidden.
    pub fn id(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Music => "music",
            Self::Volume => "volume",
            Self::Clipboard => "clipboard",
            Self::Quick => "quick",
            Self::Today => "today",
            Self::Notifications => "notifications",
            Self::Agent => "agent",
            Self::Heard => "heard",
            Self::Timer => "timer",
            Self::Machine => "machine",
            Self::Privacy => "privacy",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Update => "Update",
            Self::Music => "Music",
            Self::Volume => "Volume",
            Self::Clipboard => "Clipboard",
            Self::Quick => "Do now",
            Self::Today => "Today",
            Self::Notifications => "Notifications",
            Self::Agent => "Agent",
            Self::Heard => "Heard",
            // Its id stays the timer's, so a panel hidden before is still hidden.
            Self::Timer => "Focus",
            Self::Machine => "Machine",
            Self::Privacy => "Mic and camera",
        }
    }

    /// What is played and typed on the left, what works and what is watched on the right.
    pub fn side(self) -> Side {
        match self {
            Self::Music | Self::Volume | Self::Clipboard | Self::Quick | Self::Today => Side::Left,
            Self::Update | Self::Notifications | Self::Agent | Self::Heard | Self::Timer | Self::Machine | Self::Privacy => Side::Right,
        }
    }

    /// Inner SVG markup of its 16×16 stroke icon.
    pub fn icon(self) -> &'static str {
        match self {
            Self::Update => r#"<path d="M8 2.5v8M4.75 7.5L8 10.75l3.25-3.25M3 13.5h10"/>"#,
            Self::Music => {
                r#"<path d="M6 12.25V3.5l7-1.5v8.75"/><circle cx="4.25" cy="12.25" r="1.75"/><circle cx="11.25" cy="10.75" r="1.75"/>"#
            }
            Self::Volume => {
                r#"<path d="M2.75 6v4h2.5l3.5 3V3l-3.5 3z"/><path d="M11 5.75a3.25 3.25 0 0 1 0 4.5M12.75 4a5.75 5.75 0 0 1 0 8"/>"#
            }
            Self::Clipboard => r#"<rect x="3.5" y="3" width="9" height="11" rx="1.75"/><path d="M6 3V2.25h4V3M6 7h4M6 10h4"/>"#,
            Self::Quick => r#"<path d="M9 1.75 3.5 9H8l-1 5.25L12.5 7H8z"/>"#,
            Self::Today => r#"<rect x="2.5" y="3.5" width="11" height="10" rx="1.75"/><path d="M2.5 6.5h11M5.5 2v3M10.5 2v3"/>"#,
            Self::Heard => r#"<path d="M2.5 4.5h11M2.5 8h7M2.5 11.5h9"/>"#,
            Self::Notifications => r#"<path d="M4.5 11V7.25a3.5 3.5 0 0 1 7 0V11l1 1.5h-9zM6.5 14h3"/>"#,
            Self::Agent => r#"<path d="M2.5 3.5h11v7.25h-6.25L4.25 13v-2.25h-1.75z"/>"#,
            Self::Timer => r#"<circle cx="8" cy="8" r="5.5"/><circle cx="8" cy="8" r="1.5"/>"#,
            Self::Machine => {
                r#"<rect x="4.5" y="4.5" width="7" height="7" rx="1.25"/><path d="M6.5 2.5v2M9.5 2.5v2M6.5 11.5v2M9.5 11.5v2M2.5 6.5h2M2.5 9.5h2M11.5 6.5h2M11.5 9.5h2"/>"#
            }
            Self::Privacy => r#"<rect x="6" y="2" width="4" height="7.5" rx="2"/><path d="M3.75 7.75a4.25 4.25 0 0 0 8.5 0M8 12v2"/>"#,
        }
    }
}

/// The notifications of one app, as the panel shows them: one row, however many there are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The app's id, as the notification center knows its source.
    pub source: String,
    pub label: String,
    /// Inner SVG markup of its 16×16 icon.
    pub icon: String,
    pub count: usize,
    /// What the newest says, with who says it.
    pub latest: String,
    /// When the newest arrived, in ms since the epoch.
    pub at: u64,
    /// The id of each, newest first: what dismissing the row takes away.
    pub ids: Vec<String>,
    /// The newest one's first button, which pressing the row presses: its id and its label.
    pub action: Option<(String, String)>,
}

/// The history, newest first, gathered by app: the apps in the order of their newest notification.
pub fn grouped(history: &[Notification]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for notification in history {
        if let Some(group) = groups.iter_mut().find(|group| group.source == notification.source.id) {
            group.count += 1;
            group.ids.push(notification.id.clone());
            continue;
        }
        let latest = match (notification.title.is_empty(), notification.body.is_empty()) {
            (false, false) => format!("{}: {}", notification.title, notification.body),
            (false, true) => notification.title.clone(),
            (true, false) => notification.body.clone(),
            (true, true) => notification.source.label.clone(),
        };
        groups.push(Group {
            source: notification.source.id.clone(),
            label: notification.source.label.clone(),
            icon: notification.icon.clone(),
            count: 1,
            latest,
            at: notification.at,
            ids: vec![notification.id.clone()],
            action: notification.actions.first().map(|action| (action.id.clone(), action.label.clone())),
        });
    }
    groups
}

/// What the notifications panel says at its end: how many are unread, if any.
pub fn unread_line(history: &[Notification]) -> String {
    match history.iter().filter(|notification| !notification.seen).count() {
        0 => String::new(),
        unread => format!("{unread} new"),
    }
}

/// What a focus session is called in the panel's header, from the countdown's state.
pub fn focus_line(state: crate::widgets::timer::State) -> String {
    use crate::widgets::timer::State;
    match state {
        State::Idle { duration } => format!("{} min", duration.div_ceil(60_000)),
        State::Running { .. } => "running".into(),
        State::Paused { .. } => "paused".into(),
        State::Done { .. } => "done".into(),
    }
}

/// The commands of the "Do now" panel, in order: the ones a hand reaches for without a shortcut in mind.
pub const QUICK: [&str; 4] = ["screenshot.capture", "zones.pick", "dictation.toggle", "tts.read"];

/// A row of a list of actions of this height.
pub const QUICK_ROW: f32 = 40.0;
/// A row of the notifications panel.
pub const NOTE_ROW: f32 = 44.0;
/// The room of the focus panel's ring.
pub const FOCUS_RING: f32 = 76.0;
/// A switch's row.
pub const SWITCH_ROW: f32 = 32.0;
/// The body of the focus panel: the ring and its buttons, then the two switches.
pub const FOCUS_BODY: f32 = FOCUS_RING + 12.0 + 2.0 * SWITCH_ROW + 4.0;

/// The body of the update panel: what the release says (two lines), then the buttons.
pub const UPDATE_NOTES: f32 = 34.0;
pub const UPDATE_BODY: f32 = UPDATE_NOTES + 6.0 + 32.0;

/// What the update panel's main button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateAction {
    /// Downloads, installs and restarts.
    Install,
    /// Under way: nothing to press.
    Busy,
    /// The install failed: the releases page, for a hand-made install.
    Releases,
}

/// What the update panel says for the updater's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateView {
    /// At the end of the header: the version, or how it stands.
    pub state: String,
    /// Under the header, two lines at most.
    pub text: String,
    pub label: &'static str,
    pub action: UpdateAction,
    /// Whether "Later" is offered: not while it downloads.
    pub later: bool,
}

/// The release notes as a sentence or two: the headings and the markers go, a bullet's bold scope
/// stays as plain text, and what is left of the first lines is joined.
pub fn release_line(notes: &str) -> String {
    let lines: Vec<String> = crate::settings::about::note_lines(notes)
        .into_iter()
        .filter(|(text, heading)| !heading && !text.is_empty())
        .map(|(text, _)| text.trim_start_matches("• ").replace("**", ""))
        .take(2)
        .collect();
    lines.join(". ")
}

/// The panel for the updater's state, or none: an update that is out and not put off, one being
/// installed, or an install that failed after the person asked for it. `dismissed` is the version
/// put off with "Later"; `tried`, whether an install was asked for.
pub fn update_view(state: &ain_core::updater::State, dismissed: Option<&str>, tried: bool) -> Option<UpdateView> {
    use ain_core::updater::State;
    match state {
        State::Available { version, notes } if dismissed != Some(version.as_str()) => {
            let text = notes
                .as_deref()
                .map(release_line)
                .filter(|line| !line.is_empty())
                .unwrap_or_else(|| format!("Version {version} is ready to install."));
            Some(UpdateView { state: version.clone(), text, label: "Install and restart", action: UpdateAction::Install, later: true })
        }
        State::Downloading { version, received, total } => {
            let percent = total.filter(|total| *total > 0).map(|total| (received * 100 / total).min(100));
            let text = match percent {
                Some(percent) => format!("Downloading {version}, {percent} %. AiN restarts by itself when it is done."),
                None => format!("Downloading {version}. AiN restarts by itself when it is done."),
            };
            Some(UpdateView { state: "installing".into(), text, label: "Installing…", action: UpdateAction::Busy, later: false })
        }
        State::Installing { version } => Some(UpdateView {
            state: "installing".into(),
            text: format!("Installing {version}. AiN restarts by itself."),
            label: "Installing…",
            action: UpdateAction::Busy,
            later: false,
        }),
        State::Failed { message } if tried => Some(UpdateView {
            state: "failed".into(),
            text: message.clone(),
            label: "See the releases",
            action: UpdateAction::Releases,
            later: true,
        }),
        _ => None,
    }
}

/// A row of the month, and the row of the days' initials above them.
pub const DAY_ROW: f32 = 28.0;
pub const INITIALS_ROW: f32 = 18.0;
/// A line of what was heard.
pub const HEARD_ROW: f32 = 36.0;
/// How many lines of it the panel shows, and how long "Copied" stays where its time was.
pub const HEARD_LINES: usize = 2;
pub const COPIED_FOR: u64 = 1500;

/// The body of the month panel for `weeks` rows of days: the initials, then the weeks. The first
/// row sits closer to the header than a list's does, as the notifications' do.
pub fn month_body(weeks: usize) -> f32 {
    INITIALS_ROW + weeks as f32 * DAY_ROW - 4.0
}

/// Whether the panel of what was heard is there: while the computer listens, or once it has heard something.
pub fn heard_present(phase: &Hearing, lines: &[Line]) -> bool {
    !matches!(phase, Hearing::Idle) || !lines.is_empty()
}

/// What the panel says at its end: how the listening stands.
pub fn heard_state(phase: &Hearing) -> String {
    match phase {
        Hearing::Idle => "stopped".into(),
        Hearing::NeedsModel => "needs a model".into(),
        Hearing::Listening { seconds, .. } => format!("listening {}", crate::widgets::timer::fmt(seconds.max(0.0).floor() as u64 * 1000)),
        Hearing::Finishing => "finishing".into(),
        Hearing::Error { .. } => "error".into(),
    }
}

/// What the button of the panel does, in a word; none while it can do nothing.
pub fn heard_button(phase: &Hearing) -> Option<&'static str> {
    match phase {
        Hearing::Idle | Hearing::Error { .. } => Some("Listen"),
        Hearing::NeedsModel => Some("Set up"),
        Hearing::Listening { .. } => Some("Stop"),
        Hearing::Finishing => None,
    }
}

/// The newest lines, newest first.
pub fn latest_lines(lines: &[Line]) -> Vec<&Line> {
    lines.iter().rev().take(HEARD_LINES).collect()
}

/// The listening as the panel tracks it: what changes how it reads. The level moves twenty times a
/// second and is not drawn, so only a change of the phase or of the whole second is one.
pub fn hearing_key(phase: &Hearing) -> (u8, u32) {
    match phase {
        Hearing::Idle => (0, 0),
        Hearing::NeedsModel => (1, 0),
        Hearing::Listening { seconds, .. } => (2, seconds.max(0.0) as u32),
        Hearing::Finishing => (3, 0),
        Hearing::Error { .. } => (4, 0),
    }
}

/// What the settings keep to say the chat in the middle is hidden, as a panel's id says it.
pub const CHAT_ID: &str = "chat";

/// Whether what is called `id` is on show, given the ids the settings say are hidden.
pub fn is_shown(hidden: &[String], id: &str) -> bool {
    !hidden.iter().any(|hidden| hidden == id)
}

/// The hidden ids once `id` is toggled: hidden if it was shown, shown if it was hidden. Ids this
/// version doesn't know are kept, so a newer version's choices survive.
pub fn toggled_id(hidden: &[String], id: &str) -> Vec<String> {
    if is_shown(hidden, id) {
        hidden.iter().cloned().chain([id.to_string()]).collect()
    } else {
        hidden.iter().filter(|other| *other != id).cloned().collect()
    }
}

/// Whether `panel` is on show, given the ids the settings say are hidden.
pub fn shown(hidden: &[String], panel: Panel) -> bool {
    is_shown(hidden, panel.id())
}

/// The hidden ids once `panel` is toggled.
pub fn toggled(hidden: &[String], panel: Panel) -> Vec<String> {
    toggled_id(hidden, panel.id())
}

/// The panels of a column, shown or not, from the top down.
pub fn column(side: Side) -> impl Iterator<Item = Panel> {
    Panel::ALL.into_iter().filter(move |panel| panel.side() == side)
}

/// What a panel's frame takes around its body, in px: padding, the header row and the gap under it.
pub const PAD_TOP: f32 = 14.0;
pub const PAD_BOTTOM: f32 = 16.0;
pub const HEADER: f32 = 20.0;
pub const INSET: f32 = 12.0;
/// The room between two panels of a column.
pub const GAP: f32 = 12.0;
/// A row of a list.
pub const ROW: f32 = 36.0;
/// The most rows a list shows.
pub const MOST_ROWS: usize = 3;

/// The height of a panel whose body is `body` tall.
pub fn framed(body: f32) -> f32 {
    PAD_TOP + HEADER + INSET + body + PAD_BOTTOM
}

/// The body of a panel that has nothing to show: one line saying so.
pub const EMPTY_BODY: f32 = 20.0;

/// How tall a body of `rows` rows is, `row` px each with `gap` between them.
pub fn stacked(rows: usize, row: f32, gap: f32) -> f32 {
    if rows == 0 { 0.0 } else { rows as f32 * row + (rows - 1) as f32 * gap }
}

/// A rate in bytes per second, as a short number with its unit: "590 B/s", "1.2 MB/s".
pub fn rate(bytes: f64) -> String {
    const UNITS: [&str; 4] = ["B/s", "KB/s", "MB/s", "GB/s"];
    let (mut value, mut unit) = (bytes.max(0.0), 0);
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 || value >= 100.0 { format!("{value:.0} {}", UNITS[unit]) } else { format!("{value:.1} {}", UNITS[unit]) }
}

/// Memory as "26 / 31 GB", a gigabyte being 2³⁰ bytes, as an operating system says it.
pub fn memory(used: u64, total: u64) -> String {
    let gigabytes = |bytes: u64| (bytes as f64 / (1u64 << 30) as f64).round() as u64;
    format!("{} / {} GB", gigabytes(used), gigabytes(total))
}

/// How full the memory is, 0–1.
pub fn memory_part(used: u64, total: u64) -> f32 {
    if total == 0 { 0.0 } else { (used as f32 / total as f32).clamp(0.0, 1.0) }
}

/// A level 0–1 as a whole percent.
pub fn percent(level: f32) -> u32 {
    (level.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// Who uses the microphone or the camera: "Teams", "Teams and Zoom", "Teams, Zoom and 2 more".
pub fn who(apps: &[String]) -> String {
    match apps {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} more", rest.len()),
    }
}

/// What the privacy panel says, and whether it is something to look at.
pub fn privacy_line(mic: &[String], camera: &[String]) -> (String, bool) {
    let both = || {
        let mut apps: Vec<String> = Vec::new();
        for app in mic.iter().chain(camera) {
            if !apps.contains(app) {
                apps.push(app.clone());
            }
        }
        apps
    };
    match (mic.is_empty(), camera.is_empty()) {
        (true, true) => ("Nothing is listening or watching".into(), false),
        (false, true) => (format!("{} uses the microphone", who(mic)), true),
        (true, false) => (format!("{} uses the camera", who(camera)), true),
        (false, false) => (format!("{} use the microphone and the camera", who(&both())), true),
    }
}

/// How an agent harness is called: its id as the cockpit keeps it, in words.
pub fn harness_name(id: &str) -> String {
    match id {
        "claude" => "Claude Code".into(),
        "codex" => "Codex".into(),
        "opencode" => "OpenCode".into(),
        "gemini" => "Gemini CLI".into(),
        other => {
            let mut letters = other.chars();
            letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
        }
    }
}

/// How the agent's state reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    /// Nothing is happening.
    Quiet,
    /// At work.
    Working,
    /// Waits for the user's yes: the one thing in the overview that asks for something.
    Asking,
    /// Something is wrong.
    Wrong,
}

/// What the agent panel says in its headline and under it, and how to take it. Without a
/// harness running, the headline says so rather than repeat the panel's own name.
pub fn agent_line(view: &View) -> (String, String, Mood) {
    let who = view.harness.as_deref().or(view.held.as_deref()).map(harness_name);
    let name = who.clone().unwrap_or_else(|| "No agent running".into());
    match &view.phase {
        Phase::Idle if who.is_none() => (name, "Ask it something to start one".into(), Mood::Quiet),
        Phase::Idle if view.harness.is_none() => (name, "Goes on when you write".into(), Mood::Quiet),
        Phase::Idle => (name, "Ready for a request".into(), Mood::Quiet),
        Phase::Starting => (name, "Starting…".into(), Mood::Working),
        Phase::Thinking => (name, "Working on it…".into(), Mood::Working),
        Phase::Asking { ask } => (name, format!("Waiting for your answer: {}", ask.title), Mood::Asking),
        Phase::Missing { harness, .. } => (harness_name(harness), "Isn't installed".into(), Mood::Wrong),
        Phase::Failed { message } => (name, message.clone(), Mood::Wrong),
    }
}

/// The widest the agent's chat gets, and the narrowest that is still worth showing.
const CHAT_MOST: f32 = 840.0;
const CHAT_LEAST: f32 = 380.0;
/// With a rail beside it, the narrowest it is still given: the rail is what gives way below it.
const CHAT_WITH_RAIL: f32 = 600.0;
/// The room kept between a column and the chat.
const CHAT_GAP: f32 = 24.0;
/// The widest the rail of conversations gets, the narrowest that is still worth showing, and the
/// room kept between it and the chat.
const RAIL_MOST: f32 = 280.0;
const RAIL_LEAST: f32 = 220.0;
const RAIL_GAP: f32 = 20.0;
/// How tall the chat is for its width, when the window has the room: a page, not a strip.
const TALL: f32 = 1.35;

/// Where the chat and its rail go: how wide each is, and how tall the chat is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChatLayout {
    pub chat: f32,
    /// The rail of conversations on its left, when the window has room for it.
    pub rail: Option<f32>,
}

/// The chat in a window `viewport` wide, whose columns are `column` wide at `margin` from its
/// edges: centred between them, as wide as it can be up to `CHAT_MOST`, and with a rail on its left
/// when what is left of the room beside it is enough (the chat gives up width, down to
/// `CHAT_WITH_RAIL`, rather than lose the rail). `None` where the columns leave too little room.
pub fn chat_layout(viewport: f32, column: f32, margin: f32) -> Option<ChatLayout> {
    let room = viewport - 2.0 * (margin + column + CHAT_GAP);
    if room < CHAT_LEAST {
        return None;
    }
    let with_rail = room.min(CHAT_MOST).min(room - 2.0 * (RAIL_LEAST + RAIL_GAP));
    if with_rail >= CHAT_WITH_RAIL {
        let beside = (room - with_rail) / 2.0 - RAIL_GAP;
        return Some(ChatLayout { chat: with_rail, rail: Some(beside.min(RAIL_MOST)) });
    }
    Some(ChatLayout { chat: room.min(CHAT_MOST), rail: None })
}

/// How tall the chat is in `room` px of height, for its `width`: the room it has, never more than a
/// page of that width; and where it starts, centred in what it doesn't use.
pub fn chat_height(room: f32, width: f32) -> (f32, f32) {
    let height = room.min(width * TALL).max(320.0_f32.min(room));
    (height, ((room - height) / 2.0).max(0.0))
}

/// Whether the agent is at work: nothing new is asked meanwhile.
pub fn busy(view: &View) -> bool {
    matches!(view.phase, Phase::Starting | Phase::Thinking | Phase::Asking { .. })
}

/// What sending `typed` asks of the agent: the text without the space around it. Nothing when
/// there is none, or while the agent works.
pub fn to_send(typed: &str, view: &View) -> Option<String> {
    let text = typed.trim();
    (!text.is_empty() && !busy(view)).then(|| text.to_string())
}

/// The last thing the user asked, which "Try again" asks once more.
pub fn last_prompt(view: &View) -> Option<&str> {
    view.entries.iter().rev().find_map(|entry| match entry {
        Entry::User { text } => Some(text.as_str()),
        _ => None,
    })
}

/// What the empty chat offers to ask.
pub const SUGGESTIONS: [&str; 3] = ["What can you do here?", "What is in your working folder?", "Draft a short to-do list for today"];

/// Whether a transcript `scrolled` px down, of `most` it can, is at its end (a little short of it
/// counts): what is new then keeps it there, and what is read higher up is left be.
pub fn at_end(scrolled: f32, most: f32) -> bool {
    most - scrolled <= 24.0
}

/// A signature of what the transcript says: how many entries, and how much text they hold in all.
/// It changes when an entry is added or one grows as the agent writes it.
pub fn transcript_size(view: &View) -> (usize, usize) {
    let text = view
        .entries
        .iter()
        .map(|entry| match entry {
            Entry::User { text } | Entry::Agent { text } | Entry::Note { text } => text.len(),
            Entry::Tool { title, status, .. } => title.len() + *status as usize,
            Entry::Plan { steps } => steps.iter().map(|step| step.text.len() + usize::from(step.done)).sum(),
        })
        .sum();
    (view.entries.len(), text)
}

/// How a timer or a deadline reads: "42 s" under a minute, "3:12" over.
pub fn countdown(seconds: u64) -> String {
    if seconds < 60 { format!("{seconds} s") } else { format!("{}:{:02}", seconds / 60, seconds % 60) }
}

/// The minutes a typed duration means: "12", "12 min", "1h30", "1 h 30", "90m". `None` when it
/// isn't one, or is none or more than a day.
pub fn minutes_in(text: &str) -> Option<u64> {
    let text = text.trim().to_lowercase().replace(',', ".");
    let digits_then = |text: &str| -> Option<(f64, String)> {
        let end = text.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(text.len());
        let (number, rest) = text.split_at(end);
        Some((number.parse().ok()?, rest.trim().to_string()))
    };
    let (first, rest) = digits_then(&text)?;
    let minutes = match rest.as_str() {
        "" | "m" | "min" | "mins" | "minute" | "minutes" => first,
        "h" | "hr" | "hour" | "hours" => first * 60.0,
        _ => {
            // "1h30", "1 h 30 min".
            let after_hours = rest
                .strip_prefix("hours")
                .or_else(|| rest.strip_prefix("hour"))
                .or_else(|| rest.strip_prefix("hr"))
                .or_else(|| rest.strip_prefix('h'))?;
            let (more, tail) = digits_then(after_hours.trim())?;
            if !matches!(tail.as_str(), "" | "m" | "min" | "mins" | "minute" | "minutes") {
                return None;
            }
            first * 60.0 + more
        }
    };
    (minutes.is_finite() && (1.0..=1440.0).contains(&minutes.round())).then_some(minutes.round() as u64)
}

#[cfg(test)]
mod tests {
    use ain_core::features::cockpit::Ask;

    use super::*;

    fn note(id: &str, source: &str, title: &str, body: &str, seen: bool) -> Notification {
        use ain_core::notifications::{NoticeAction, Source, Urgency};
        Notification {
            id: id.into(),
            source: Source::new(source, source.to_uppercase(), "<path/>"),
            title: title.into(),
            body: body.into(),
            icon: "<circle/>".into(),
            actions: vec![NoticeAction { id: "open".into(), label: "Open".into() }],
            urgency: Urgency::Normal,
            tag: None,
            category: None,
            transient: false,
            at: 1000 + id.len() as u64,
            seen,
        }
    }

    #[test]
    fn gathers_the_history_by_app_in_the_order_of_the_newest() {
        let history = [
            note("a", "chat", "Ellie", "are you coming?", false),
            note("b", "mail", "Invoice", "", true),
            note("c", "chat", "Ellie", "hello", true),
            note("d", "ci", "", "", true),
        ];
        let groups = grouped(&history);
        assert_eq!(
            groups.iter().map(|group| (group.source.as_str(), group.count)).collect::<Vec<_>>(),
            [("chat", 2), ("mail", 1), ("ci", 1)]
        );
        // The row says the newest one, with who said it; where there is nothing to say, who the app is.
        assert_eq!(groups[0].latest, "Ellie: are you coming?");
        assert_eq!(groups[1].latest, "Invoice");
        assert_eq!(groups[2].latest, "CI");
        assert_eq!(groups[0].ids, ["a", "c"]);
        assert_eq!(groups[0].action, Some(("open".into(), "Open".into())));
        assert!(grouped(&[]).is_empty());
    }

    #[test]
    fn counts_what_was_not_seen() {
        assert_eq!(unread_line(&[]), "");
        assert_eq!(unread_line(&[note("a", "chat", "x", "", true)]), "");
        assert_eq!(
            unread_line(&[note("a", "chat", "x", "", false), note("b", "chat", "y", "", false), note("c", "chat", "z", "", true)]),
            "2 new"
        );
    }

    #[test]
    fn names_a_focus_by_its_state() {
        use crate::widgets::timer::State;
        assert_eq!(focus_line(State::Idle { duration: 25 * 60_000 }), "25 min");
        assert_eq!(focus_line(State::Idle { duration: 90_000 }), "2 min");
        assert_eq!(focus_line(State::Running { duration: 1, ends_at: 2 }), "running");
        assert_eq!(focus_line(State::Paused { duration: 1, left: 1 }), "paused");
        assert_eq!(focus_line(State::Done { duration: 1 }), "done");
    }

    #[test]
    fn puts_the_notifications_above_the_agent_and_the_quick_actions_under_the_clipboard() {
        let right: Vec<_> = column(Side::Right).collect();
        assert_eq!(right, [Panel::Update, Panel::Notifications, Panel::Agent, Panel::Heard, Panel::Timer, Panel::Machine, Panel::Privacy]);
        assert_eq!(column(Side::Left).skip(3).collect::<Vec<_>>(), [Panel::Quick, Panel::Today]);
        // A panel hidden before the focus took the timer's place stays hidden.
        assert_eq!(Panel::Timer.id(), "timer");
    }

    fn heard(text: &str) -> Line {
        Line { at: 1, text: text.into() }
    }

    #[test]
    fn shows_what_was_heard_only_while_listening_or_once_there_is_something() {
        let listening = Hearing::Listening { level: 0.2, seconds: 42.7 };
        assert!(!heard_present(&Hearing::Idle, &[]));
        assert!(heard_present(&listening, &[]));
        assert!(heard_present(&Hearing::Idle, &[heard("a")]));
        assert!(heard_present(&Hearing::NeedsModel, &[]));
    }

    #[test]
    fn says_how_the_listening_stands_and_what_the_button_does() {
        assert_eq!(heard_state(&Hearing::Listening { level: 0.0, seconds: 42.7 }), "listening 0:42");
        assert_eq!(heard_state(&Hearing::Listening { level: 0.0, seconds: 125.0 }), "listening 2:05");
        assert_eq!(heard_state(&Hearing::Idle), "stopped");
        assert_eq!(heard_button(&Hearing::Idle), Some("Listen"));
        assert_eq!(heard_button(&Hearing::Listening { level: 0.0, seconds: 0.0 }), Some("Stop"));
        assert_eq!(heard_button(&Hearing::NeedsModel), Some("Set up"));
        assert_eq!(heard_button(&Hearing::Finishing), None);
    }

    #[test]
    fn lists_the_newest_lines_first_and_counts_a_second_not_a_level() {
        let lines = [heard("a"), heard("b"), heard("c")];
        assert_eq!(latest_lines(&lines).iter().map(|line| line.text.as_str()).collect::<Vec<_>>(), ["c", "b"]);
        assert!(latest_lines(&[]).is_empty());
        let at = |level, seconds| hearing_key(&Hearing::Listening { level, seconds });
        assert_eq!(at(0.1, 3.1), at(0.9, 3.9));
        assert_ne!(at(0.1, 3.9), at(0.1, 4.0));
    }

    #[test]
    fn sizes_the_month_by_its_weeks() {
        assert_eq!(month_body(5), 18.0 + 5.0 * 28.0 - 4.0);
        assert!(month_body(6) > month_body(5));
    }

    fn ids(hidden: &[&str]) -> Vec<String> {
        hidden.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn every_panel_has_its_own_id_and_a_side() {
        let all: std::collections::BTreeSet<_> = Panel::ALL.iter().map(|panel| panel.id()).collect();
        assert_eq!(all.len(), Panel::ALL.len());
        assert_eq!(column(Side::Left).collect::<Vec<_>>(), [Panel::Music, Panel::Volume, Panel::Clipboard, Panel::Quick, Panel::Today]);
        assert_eq!(column(Side::Right).count(), 7);
        assert!(Panel::ALL.iter().all(|panel| !panel.label().is_empty() && panel.icon().starts_with('<')));
    }

    #[test]
    fn hides_and_shows_a_panel_keeping_ids_it_doesnt_know() {
        let hidden = ids(&["machine", "from-a-newer-version"]);
        assert!(!shown(&hidden, Panel::Machine) && shown(&hidden, Panel::Music));
        assert_eq!(toggled(&hidden, Panel::Music), ids(&["machine", "from-a-newer-version", "music"]));
        assert_eq!(toggled(&hidden, Panel::Machine), ids(&["from-a-newer-version"]));
        assert_eq!(toggled(&toggled(&hidden, Panel::Timer), Panel::Timer), hidden);
    }

    #[test]
    fn hides_and_shows_the_chat_with_the_same_list_as_the_panels() {
        let hidden = ids(&["machine"]);
        assert!(is_shown(&hidden, CHAT_ID));
        let without = toggled_id(&hidden, CHAT_ID);
        assert_eq!(without, ids(&["machine", "chat"]));
        assert!(!is_shown(&without, CHAT_ID) && shown(&without, Panel::Music), "a panel's id is not the chat's");
        assert_eq!(toggled_id(&without, CHAT_ID), hidden);
        assert!(Panel::ALL.iter().all(|panel| panel.id() != CHAT_ID), "no panel takes the chat's id");
    }

    #[test]
    fn frames_a_body_and_stacks_rows() {
        assert_eq!(framed(0.0), PAD_TOP + HEADER + INSET + PAD_BOTTOM);
        assert_eq!(stacked(0, ROW, 4.0), 0.0);
        assert_eq!(stacked(3, 36.0, 4.0), 116.0);
    }

    #[test]
    fn says_a_rate_in_a_short_number_and_its_unit() {
        assert_eq!(rate(0.0), "0 B/s");
        assert_eq!(rate(590.0), "590 B/s");
        assert_eq!(rate(1_234.0), "1.2 KB/s");
        assert_eq!(rate(250_000.0), "250 KB/s");
        assert_eq!(rate(3_400_000.0), "3.4 MB/s");
        assert_eq!(rate(-5.0), "0 B/s");
    }

    #[test]
    fn says_memory_in_gigabytes_and_how_full_it_is() {
        const GB: u64 = 1 << 30;
        assert_eq!(memory(26 * GB, 31 * GB), "26 / 31 GB");
        assert_eq!(memory_part(GB, 4 * GB), 0.25);
        assert_eq!(memory_part(1, 0), 0.0);
        assert_eq!(memory_part(5, 4), 1.0);
        assert_eq!(percent(0.499), 50);
        assert_eq!(percent(1.7), 100);
    }

    #[test]
    fn names_who_uses_the_microphone() {
        let apps = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        assert_eq!(who(&apps(&[])), "");
        assert_eq!(who(&apps(&["Teams"])), "Teams");
        assert_eq!(who(&apps(&["Teams", "Zoom"])), "Teams and Zoom");
        assert_eq!(who(&apps(&["Teams", "Zoom", "Slack", "Meet"])), "Teams, Zoom and 2 more");
        assert_eq!(privacy_line(&[], &[]), ("Nothing is listening or watching".into(), false));
        assert_eq!(privacy_line(&apps(&["Teams"]), &[]), ("Teams uses the microphone".into(), true));
        assert_eq!(privacy_line(&[], &apps(&["Zoom"])), ("Zoom uses the camera".into(), true));
        assert_eq!(privacy_line(&apps(&["Zoom"]), &apps(&["Zoom"])).0, "Zoom use the microphone and the camera");
    }

    #[test]
    fn calls_a_harness_by_its_name() {
        assert_eq!(harness_name("claude"), "Claude Code");
        assert_eq!(harness_name("opencode"), "OpenCode");
        assert_eq!(harness_name("aider"), "Aider");
        assert_eq!(harness_name(""), "");
    }

    #[test]
    fn says_what_the_agent_is_doing() {
        let view = |phase| View { phase, harness: Some("codex".into()), ..View::default() };
        assert_eq!(agent_line(&View::default()), ("No agent running".into(), "Ask it something to start one".into(), Mood::Quiet));
        assert_eq!(agent_line(&view(Phase::Idle)), ("Codex".into(), "Ready for a request".into(), Mood::Quiet));
        assert_eq!(agent_line(&view(Phase::Thinking)), ("Codex".into(), "Working on it…".into(), Mood::Working));
        let ask = Ask {
            id: 4,
            title: "git push".into(),
            name: None,
            kind: "other".into(),
            confirm: ain_core::features::cockpit::Confirm::Click,
            deadline: 0.0,
        };
        assert_eq!(agent_line(&view(Phase::Asking { ask })), ("Codex".into(), "Waiting for your answer: git push".into(), Mood::Asking));
        let missing = Phase::Missing { harness: "claude".into(), install: String::new() };
        assert_eq!(agent_line(&view(missing)), ("Claude Code".into(), "Isn't installed".into(), Mood::Wrong));
        assert_eq!(agent_line(&view(Phase::Failed { message: "no network".into() })).2, Mood::Wrong);
    }

    #[test]
    fn counts_down_in_seconds_then_in_minutes() {
        assert_eq!(
            (countdown(0), countdown(42), countdown(60), countdown(192)),
            ("0 s".into(), "42 s".into(), "1:00".into(), "3:12".into())
        );
    }

    #[test]
    fn reads_a_typed_duration() {
        for (typed, minutes) in [
            ("12", 12),
            (" 12 min ", 12),
            ("90m", 90),
            ("1h", 60),
            ("1 h", 60),
            ("1h30", 90),
            ("1 h 30", 90),
            ("1h30min", 90),
            ("2 hours", 120),
            ("1,5h", 90),
            ("1440", 1440),
        ] {
            assert_eq!(minutes_in(typed), Some(minutes), "{typed:?}");
        }
        for typed in ["", "abc", "0", "1441", "-5", "5 s", "1h x", "h30", "1h30x", "."] {
            assert_eq!(minutes_in(typed), None, "{typed:?}");
        }
    }

    #[test]
    fn centres_the_chat_between_the_columns_with_a_rail_when_there_is_room() {
        // 2576 px: the columns leave 1856, the chat takes 840 and the rail 280 of what is beside it.
        assert_eq!(chat_layout(2576.0, 312.0, 24.0), Some(ChatLayout { chat: 840.0, rail: Some(280.0) }));
        // 1920 px: 1200 left; the chat gives up width (720) rather than lose the rail (220).
        assert_eq!(chat_layout(1920.0, 312.0, 24.0), Some(ChatLayout { chat: 720.0, rail: Some(220.0) }));
        // Too narrow for a rail: the chat has the room, up to its widest.
        assert_eq!(chat_layout(1700.0, 312.0, 24.0), Some(ChatLayout { chat: 840.0, rail: None }));
        assert_eq!(chat_layout(1440.0, 312.0, 24.0), Some(ChatLayout { chat: 720.0, rail: None }));
        assert_eq!(chat_layout(1099.0, 312.0, 24.0), None);
        assert_eq!(chat_layout(1100.0, 312.0, 24.0).map(|layout| layout.chat), Some(380.0));
    }

    #[test]
    fn makes_the_chat_a_page_and_centres_it_in_what_it_does_not_use() {
        // A tall window: a page of the chat's width, the rest split above and below.
        let (height, top) = chat_height(1268.0, 840.0);
        assert_eq!((height, top), (1134.0, 67.0));
        // A short one: all of it, from the top.
        assert_eq!(chat_height(900.0, 720.0), (900.0, 0.0));
        assert_eq!(chat_height(200.0, 720.0), (200.0, 0.0), "never taller than the room, though it likes 320");
    }

    #[test]
    fn sends_what_was_typed_trimmed_and_never_while_the_agent_works() {
        let view = |phase| View { phase, ..View::default() };
        assert_eq!(to_send("  list the files \n", &view(Phase::Idle)), Some("list the files".into()));
        assert_eq!(to_send(" \n ", &view(Phase::Idle)), None);
        assert_eq!(to_send("more", &view(Phase::Thinking)), None);
        assert_eq!(
            to_send("more", &view(Phase::Failed { message: "no network".into() })),
            Some("more".into()),
            "a failure can be tried again"
        );
    }

    #[test]
    fn remembers_the_last_thing_asked_to_ask_it_again() {
        let mut view = View::default();
        assert_eq!(last_prompt(&view), None);
        view.entries = vec![
            Entry::User { text: "first".into() },
            Entry::Agent { text: "done".into() },
            Entry::User { text: "second".into() },
            Entry::Agent { text: "partly".into() },
        ];
        assert_eq!(last_prompt(&view), Some("second"));
    }

    #[test]
    fn follows_a_transcript_only_from_its_end() {
        assert!(at_end(0.0, 0.0) && at_end(500.0, 510.0) && at_end(500.0, 524.0));
        assert!(!at_end(100.0, 500.0));
    }

    #[test]
    fn notices_an_entry_added_or_growing() {
        let mut view = View { entries: vec![Entry::Agent { text: "he".into() }], ..View::default() };
        let before = transcript_size(&view);
        view.entries = vec![Entry::Agent { text: "hello".into() }];
        assert_ne!(transcript_size(&view), before, "the agent wrote more");
        view.entries.push(Entry::User { text: "ok".into() });
        assert_eq!(transcript_size(&view).0, 2);
    }

    fn available(version: &str, notes: Option<&str>) -> ain_core::updater::State {
        ain_core::updater::State::Available { version: version.into(), notes: notes.map(Into::into) }
    }

    #[test]
    fn offers_an_update_that_is_out_until_it_is_put_off() {
        let state = available(
            "0.28.0",
            Some("## Features\n\n* **overview:** a month and what was heard\n* **island:** a card behind the wings\n* third"),
        );
        let view = update_view(&state, None, false).expect("an update that is out is offered");
        assert_eq!(
            (view.state.as_str(), view.label, view.action, view.later),
            ("0.28.0", "Install and restart", UpdateAction::Install, true)
        );
        assert_eq!(view.text, "overview: a month and what was heard. island: a card behind the wings");
        assert_eq!(update_view(&state, Some("0.28.0"), false), None, "put off");
        assert!(update_view(&state, Some("0.27.0"), false).is_some(), "an older one put off doesn't hide a newer");
    }

    #[test]
    fn falls_back_to_a_sentence_when_the_release_has_no_notes() {
        for notes in [None, Some(""), Some("## Features")] {
            assert_eq!(update_view(&available("1.0.0", notes), None, false).unwrap().text, "Version 1.0.0 is ready to install.");
        }
    }

    #[test]
    fn shows_the_install_as_it_goes_and_what_failed_only_when_it_was_asked_for() {
        use ain_core::updater::State;
        let down =
            update_view(&State::Downloading { version: "0.28.0".into(), received: 42, total: Some(100) }, Some("0.28.0"), true).unwrap();
        assert_eq!((down.action, down.later, down.label), (UpdateAction::Busy, false, "Installing…"));
        assert_eq!(down.text, "Downloading 0.28.0, 42 %. AiN restarts by itself when it is done.");
        let unknown = update_view(&State::Downloading { version: "0.28.0".into(), received: 42, total: None }, None, false).unwrap();
        assert_eq!(unknown.text, "Downloading 0.28.0. AiN restarts by itself when it is done.");
        assert_eq!(
            update_view(&State::Installing { version: "0.28.0".into() }, None, false).unwrap().text,
            "Installing 0.28.0. AiN restarts by itself."
        );
        let failed = State::Failed { message: "no space left".into() };
        assert_eq!(update_view(&failed, None, false), None, "a check that failed isn't the panel's to say");
        let view = update_view(&failed, None, true).unwrap();
        assert_eq!((view.text.as_str(), view.action, view.later), ("no space left", UpdateAction::Releases, true));
    }

    #[test]
    fn has_nothing_to_say_when_there_is_nothing_to_install() {
        use ain_core::updater::State;
        for state in [State::Idle, State::Checking, State::UpToDate, State::Disabled { reason: "a debug build".into() }] {
            assert_eq!(update_view(&state, None, true), None, "{state:?}");
        }
    }
}
