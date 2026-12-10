//! What the palette lists: a result row, what running it does, and how what was typed is read.

use ain_core::features::palette::SystemAction;

use super::recent::Recent;

/// What a result is, for its icon and its label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    App,
    File,
    Folder,
    Calc,
    Web,
    Link,
    Shell,
    System,
    Command,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::File => "File",
            Self::Folder => "Folder",
            Self::Calc => "Calculator",
            Self::Web => "Web",
            Self::Link => "Link",
            Self::Shell => "Terminal",
            Self::System => "System",
            Self::Command => "Command",
        }
    }
}

/// What running a result does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    /// Starts the app with this id.
    Launch(String),
    /// Opens a file or a folder with its default app.
    Open(String),
    /// Shows a file selected in its folder.
    Reveal(String),
    /// Runs a command line in a new terminal window.
    Run(String),
    System(SystemAction),
    /// Opens an https link in the default browser.
    Url(String),
    /// Copies a text.
    Copy(String),
    /// Runs one of the app's own commands, by its full id; the command takes care of the window itself.
    Command(String),
    Settings,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    /// What the key hint says it does, e.g. "Open".
    pub label: &'static str,
    pub run: Do,
}

impl Action {
    pub fn new(label: &'static str, run: Do) -> Self {
        Self { label, run }
    }
}

/// One result row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The same across searches: what the palette remembers uses by.
    pub key: String,
    pub kind: Kind,
    pub title: String,
    pub subtitle: String,
    /// Characters of the title that matched the query, to highlight.
    pub hits: Vec<usize>,
    /// How good a result it is; the palette adds what it remembers of its uses.
    pub score: i64,
    /// On Enter or a click.
    pub primary: Action,
    /// On Ctrl+Enter, when there is one.
    pub secondary: Option<Action>,
    /// Asked before `primary` runs, for what can't be undone: Enter must be pressed again.
    pub confirm: Option<String>,
    /// Inner SVG markup of its 16×16 icon; without one (apps), it shows its initial.
    pub icon: Option<&'static str>,
    /// A shortcut to show as keycaps.
    pub shortcut: Option<String>,
    /// What Tab turns the query into: a folder's path, to browse into it.
    pub complete: Option<String>,
}

impl Item {
    /// A row with no icon, no second action and nothing matched yet: fill in what it has.
    pub fn new(key: impl Into<String>, kind: Kind, title: impl Into<String>, subtitle: impl Into<String>, primary: Action) -> Self {
        Self {
            key: key.into(),
            kind,
            title: title.into(),
            subtitle: subtitle.into(),
            hits: Vec::new(),
            score: 0,
            primary,
            secondary: None,
            confirm: None,
            icon: None,
            shortcut: None,
            complete: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    All,
    Shell,
    Web,
    Calc,
    Path,
}

/// What was typed: a prefix picks a mode (`>` a command line, `?` the web, `=` a calculation), a path browses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Query {
    pub mode: Mode,
    pub text: String,
}

impl Query {
    pub fn new(mode: Mode, text: &str) -> Self {
        Self { mode, text: text.to_string() }
    }
}

/// Whether `text` starts as a path does: "~", "~/", "/", "C:\", "\\server".
fn is_path(text: &str) -> bool {
    let separator = |c: &char| matches!(c, '/' | '\\');
    let mut chars = text.chars();
    match (chars.next(), chars.next(), chars.next()) {
        (Some('~'), None, _) | (Some('/'), ..) | (Some('\\'), Some('\\'), _) => true,
        (Some('~'), Some(second), _) => separator(&second),
        (Some(drive), Some(':'), Some(third)) => drive.is_ascii_alphabetic() && separator(&third),
        _ => false,
    }
}

pub fn parse_query(raw: &str) -> Query {
    let text = raw.trim_start();
    let mode = match text.chars().next() {
        Some('>') => Mode::Shell,
        Some('?') => Mode::Web,
        Some('=') => Mode::Calc,
        _ if is_path(text) => return Query::new(Mode::Path, text),
        _ => return Query::new(Mode::All, text.trim()),
    };
    Query::new(mode, text[1..].trim())
}

pub const MAX_SHOWN: usize = 40;

/// Items best first, what was used often and lately lifted, each key once.
pub fn rank(items: &[Item], recent: &Recent, now: u64) -> Vec<Item> {
    let mut scored: Vec<(i64, &Item)> = items.iter().map(|item| (item.score + recent.boost(&item.key, now), item)).collect();
    scored.sort_by(|(a, _), (b, _)| b.cmp(a));
    let mut shown: Vec<Item> = Vec::new();
    for (_, item) in scored {
        if shown.len() < MAX_SHOWN && !shown.iter().any(|seen| seen.key == item.key) {
            shown.push(item.clone());
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_is_typed() {
        let cases = [
            ("firefox", Mode::All, "firefox"),
            ("  > ls -la ", Mode::Shell, "ls -la"),
            ("?weather paris", Mode::Web, "weather paris"),
            ("= 2 + 2", Mode::Calc, "2 + 2"),
            ("~/Doc", Mode::Path, "~/Doc"),
            ("~", Mode::Path, "~"),
            ("/etc/hosts", Mode::Path, "/etc/hosts"),
            ("C:\\Users\\", Mode::Path, "C:\\Users\\"),
            ("c:/Users", Mode::Path, "c:/Users"),
            ("\\\\server\\share", Mode::Path, "\\\\server\\share"),
            ("~notes", Mode::All, "~notes"),
            ("C:", Mode::All, "C:"),
            ("  notes  ", Mode::All, "notes"),
            ("", Mode::All, ""),
            (">", Mode::Shell, ""),
        ];
        for (raw, mode, text) in cases {
            assert_eq!(parse_query(raw), Query::new(mode, text), "{raw:?}");
        }
    }

    fn item(key: &str, score: i64) -> Item {
        Item { score, ..Item::new(key, Kind::App, key, "", Action::new("Open", Do::Launch(key.into()))) }
    }

    fn keys(items: &[Item]) -> Vec<&str> {
        items.iter().map(|item| item.key.as_str()).collect()
    }

    #[test]
    fn puts_the_best_first_lifts_what_was_used_and_shows_each_item_once() {
        let forgetful = Recent::load(None);
        let mut recent = Recent::load(None);
        recent.note("b", 0);
        assert_eq!(keys(&rank(&[item("a", 100), item("b", 50), item("a", 10)], &forgetful, 0)), ["a", "b"]);
        assert_eq!(keys(&rank(&[item("a", 100), item("b", 50)], &recent, 0)), ["b", "a"]);
        let many: Vec<Item> = (0..60).map(|i| item(&format!("k{i}"), i)).collect();
        let shown = rank(&many, &forgetful, 0);
        assert_eq!((shown.len(), shown[0].key.as_str()), (MAX_SHOWN, "k59"));
    }
}
