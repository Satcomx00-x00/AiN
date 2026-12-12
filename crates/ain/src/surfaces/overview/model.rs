//! What the overview shows and how it is laid out, apart from any window: which panels there are,
//! which side each sits on, how tall each is, and the words and numbers they say. Kept pure so it
//! can be tested as it is.

use ain_core::features::cockpit::{Phase, View};

/// A panel of the overview. Each one answers to a widget of the island, and shows what that
/// widget knows, in a form that fits a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Music,
    Volume,
    Clipboard,
    Agent,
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
    pub const ALL: [Panel; 7] = [Self::Music, Self::Volume, Self::Clipboard, Self::Agent, Self::Timer, Self::Machine, Self::Privacy];

    /// What the settings keep to say it is hidden.
    pub fn id(self) -> &'static str {
        match self {
            Self::Music => "music",
            Self::Volume => "volume",
            Self::Clipboard => "clipboard",
            Self::Agent => "agent",
            Self::Timer => "timer",
            Self::Machine => "machine",
            Self::Privacy => "privacy",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Volume => "Volume",
            Self::Clipboard => "Clipboard",
            Self::Agent => "Agent",
            Self::Timer => "Timer",
            Self::Machine => "Machine",
            Self::Privacy => "Mic and camera",
        }
    }

    /// What is played and typed on the left, what works and what is watched on the right.
    pub fn side(self) -> Side {
        match self {
            Self::Music | Self::Volume | Self::Clipboard => Side::Left,
            Self::Agent | Self::Timer | Self::Machine | Self::Privacy => Side::Right,
        }
    }

    /// Inner SVG markup of its 16×16 stroke icon.
    pub fn icon(self) -> &'static str {
        match self {
            Self::Music => {
                r#"<path d="M6 12.25V3.5l7-1.5v8.75"/><circle cx="4.25" cy="12.25" r="1.75"/><circle cx="11.25" cy="10.75" r="1.75"/>"#
            }
            Self::Volume => {
                r#"<path d="M2.75 6v4h2.5l3.5 3V3l-3.5 3z"/><path d="M11 5.75a3.25 3.25 0 0 1 0 4.5M12.75 4a5.75 5.75 0 0 1 0 8"/>"#
            }
            Self::Clipboard => r#"<rect x="3.5" y="3" width="9" height="11" rx="1.75"/><path d="M6 3V2.25h4V3M6 7h4M6 10h4"/>"#,
            Self::Agent => r#"<path d="M2.5 3.5h11v7.25h-6.25L4.25 13v-2.25h-1.75z"/>"#,
            Self::Timer => r#"<circle cx="8" cy="9" r="5.25"/><path d="M8 9V6.5M6.5 1.75h3M12.25 4.25l1-1"/>"#,
            Self::Machine => {
                r#"<rect x="4.5" y="4.5" width="7" height="7" rx="1.25"/><path d="M6.5 2.5v2M9.5 2.5v2M6.5 11.5v2M9.5 11.5v2M2.5 6.5h2M2.5 9.5h2M11.5 6.5h2M11.5 9.5h2"/>"#
            }
            Self::Privacy => r#"<rect x="6" y="2" width="4" height="7.5" rx="2"/><path d="M3.75 7.75a4.25 4.25 0 0 0 8.5 0M8 12v2"/>"#,
        }
    }
}

/// Whether `panel` is on show, given the ids the settings say are hidden.
pub fn shown(hidden: &[String], panel: Panel) -> bool {
    !hidden.iter().any(|id| id == panel.id())
}

/// The hidden ids once `panel` is toggled: hidden if it was shown, shown if it was hidden. Ids
/// this version doesn't know are kept, so a newer version's choices survive.
pub fn toggled(hidden: &[String], panel: Panel) -> Vec<String> {
    if shown(hidden, panel) {
        hidden.iter().cloned().chain([panel.id().to_string()]).collect()
    } else {
        hidden.iter().filter(|id| *id != panel.id()).cloned().collect()
    }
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
    let who = view.harness.as_deref().map(harness_name);
    let name = who.clone().unwrap_or_else(|| "No agent running".into());
    match &view.phase {
        Phase::Idle if who.is_none() => (name, "Ask it something to start one".into(), Mood::Quiet),
        Phase::Idle => (name, "Ready for a request".into(), Mood::Quiet),
        Phase::Starting => (name, "Starting…".into(), Mood::Working),
        Phase::Thinking => (name, "Working on it…".into(), Mood::Working),
        Phase::Asking { ask } => (name, format!("Waiting for your answer: {}", ask.title), Mood::Asking),
        Phase::Missing { harness, .. } => (harness_name(harness), "Isn't installed".into(), Mood::Wrong),
        Phase::Failed { message } => (name, message.clone(), Mood::Wrong),
    }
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

    fn ids(hidden: &[&str]) -> Vec<String> {
        hidden.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn every_panel_has_its_own_id_and_a_side() {
        let all: std::collections::BTreeSet<_> = Panel::ALL.iter().map(|panel| panel.id()).collect();
        assert_eq!(all.len(), Panel::ALL.len());
        assert_eq!(column(Side::Left).collect::<Vec<_>>(), [Panel::Music, Panel::Volume, Panel::Clipboard]);
        assert_eq!(column(Side::Right).count(), 4);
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
}
