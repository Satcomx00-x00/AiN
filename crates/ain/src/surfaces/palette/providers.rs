//! The palette's sources of results: installed apps, the app's own commands, system actions, a
//! calculation, the web, a command line, and files. Each reads the query and gives its rows; the
//! palette ranks them together.

use ain_core::features::palette::{App, Hit, SystemAction};

use super::{
    calc::{Separators, calculate, plain, pretty},
    fuzzy::{Match, best, fuzzy},
    items::{Action, Do, Item, Kind, Mode, Query},
    recent::Recent,
};

pub const FILE: &str = r#"<path d="M4 1.75h5l3 3v9.5H4z"/><path d="M9 1.75v3h3"/>"#;
pub const FOLDER: &str = r#"<path d="M1.75 4.25a1 1 0 0 1 1-1h3.5l1.5 1.5h5.5a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1h-10.5a1 1 0 0 1-1-1z"/>"#;
pub const CALC: &str =
    r#"<rect x="3" y="1.75" width="10" height="12.5" rx="1.75"/><path d="M5.5 5h5M5.5 8.5h1M9.5 8.5h1M5.5 11h1M9.5 11h1"/>"#;
pub const WEB: &str = r#"<circle cx="8" cy="8" r="6.25"/><path d="M1.75 8h12.5M8 1.75c-3 3.5-3 9 0 12.5M8 1.75c3 3.5 3 9 0 12.5"/>"#;
pub const LINK: &str = r#"<path d="M6.75 9.25a3 3 0 0 0 4.25 0l2-2a3 3 0 0 0-4.25-4.25l-.75.75"/><path d="M9.25 6.75a3 3 0 0 0-4.25 0l-2 2a3 3 0 0 0 4.25 4.25l.75-.75"/>"#;
pub const SHELL: &str = r#"<rect x="1.75" y="2.75" width="12.5" height="10.5" rx="1.75"/><path d="M4.5 6.25 6.5 8l-2 1.75M8 10h3.5"/>"#;
pub const POWER: &str = r#"<path d="M8 1.75v5.5"/><path d="M4.75 3.75a5.25 5.25 0 1 0 6.5 0"/>"#;
pub const LOCK: &str = r#"<rect x="3.25" y="7" width="9.5" height="7" rx="1.5"/><path d="M5.25 7V5a2.75 2.75 0 0 1 5.5 0v2"/>"#;
pub const MOON: &str = r#"<path d="M13.25 9.5A5.75 5.75 0 1 1 6.5 2.75a4.5 4.5 0 0 0 6.75 6.75z"/>"#;
pub const RESTART: &str = r#"<path d="M13.25 8a5.25 5.25 0 1 1-1.75-3.9"/><path d="M11.75 1.5v2.75H9"/>"#;
pub const SIGN_OUT: &str = r#"<path d="M6.5 2.75h-3a1 1 0 0 0-1 1v8.5a1 1 0 0 0 1 1h3M10 5l3 3-3 3M13 8H6.25"/>"#;
pub const TRASH: &str = r#"<path d="M2.75 4.25h10.5M6.25 4.25V2.75h3.5v1.5M4 4.25l.75 9.5h6.5l.75-9.5"/>"#;
pub const SETTINGS: &str = r#"<circle cx="8" cy="8" r="2.25"/><path d="M8 1.75v1.5M8 12.75v1.5M1.75 8h1.5M12.75 8h1.5M3.6 3.6l1.05 1.05M11.35 11.35l1.05 1.05M3.6 12.4l1.05-1.05M11.35 4.65l1.05-1.05"/>"#;

/// What the palette remembers, and when it is asked.
#[derive(Clone, Copy)]
pub struct Memory<'a> {
    pub recent: &'a Recent,
    /// Unix time in ms.
    pub now: u64,
}

/// Scores `title` (and the hidden `words`) against the query; on an empty one, only what was
/// used before shows.
fn matched(text: &str, key: &str, memory: Memory, title: &str, words: &[&str]) -> Option<Match> {
    if text.is_empty() {
        return (memory.recent.boost(key, memory.now) > 0).then(|| Match { score: 0, hits: Vec::new() });
    }
    best(text, title, words)
}

/// Installed apps.
pub fn apps(apps: &[App], query: &Query, memory: Memory) -> Vec<Item> {
    if query.mode != Mode::All {
        return Vec::new();
    }
    apps.iter()
        .filter_map(|app| {
            let key = format!("app:{}", app.id);
            let m = matched(&query.text, &key, memory, &app.name, &[app.keywords.as_str()])?;
            let open = Action::new("Open", Do::Launch(app.id.clone()));
            Some(Item { hits: m.hits, score: m.score, ..Item::new(key, Kind::App, &app.name, &app.detail, open) })
        })
        .collect()
}

/// One of the app's own commands, as the palette lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandInfo {
    /// Its full id: `<widget>.<command>`.
    pub id: String,
    pub label: &'static str,
    pub description: &'static str,
    /// Its widget's icon.
    pub icon: &'static str,
    /// The shortcut in effect, if any.
    pub shortcut: Option<String>,
}

/// The app's own commands (every widget's, but the palette's `own`), its Settings, and quitting it.
pub fn commands(commands: &[CommandInfo], own: &str, query: &Query, memory: Memory) -> Vec<Item> {
    if query.mode != Mode::All {
        return Vec::new();
    }
    let listed = commands.iter().filter(|command| command.id != own).map(|command| Item {
        icon: (!command.icon.is_empty()).then_some(command.icon),
        shortcut: command.shortcut.clone(),
        ..Item::new(
            format!("command:{}", command.id),
            Kind::Command,
            command.label,
            command.description,
            Action::new("Run", Do::Command(command.id.clone())),
        )
    });
    let app = [
        Item {
            icon: Some(SETTINGS),
            ..Item::new("ain:settings", Kind::Command, "AiN settings", "Widgets, shortcuts, appearance", Action::new("Open", Do::Settings))
        },
        Item {
            icon: Some(POWER),
            ..Item::new("ain:quit", Kind::Command, "Quit AiN", "Close the island and everything it runs", Action::new("Quit", Do::Quit))
        },
    ];
    listed
        .chain(app)
        .filter_map(|item| {
            let m = matched(&query.text, &item.key, memory, &item.title, &[item.subtitle.as_str(), "ain"])?;
            Some(Item { hits: m.hits, score: m.score, ..item })
        })
        .collect()
}

pub struct SystemEntry {
    pub action: SystemAction,
    pub title: &'static str,
    pub words: &'static str,
    pub icon: &'static str,
    /// Asked before, when the settings say so: it ends what the user is doing.
    pub last: Option<&'static str>,
}

/// What the trash is called on this system.
pub const fn trash_title(windows: bool) -> &'static str {
    if windows { "Empty the Recycle Bin" } else { "Empty the Trash" }
}

pub const SYSTEM: [SystemEntry; 6] = [
    SystemEntry { action: SystemAction::Lock, title: "Lock", words: "lock screen", icon: LOCK, last: None },
    SystemEntry { action: SystemAction::Sleep, title: "Sleep", words: "suspend standby", icon: MOON, last: None },
    SystemEntry {
        action: SystemAction::SignOut,
        title: "Sign out",
        words: "log out logout log off logoff",
        icon: SIGN_OUT,
        last: Some("sign out"),
    },
    SystemEntry { action: SystemAction::Restart, title: "Restart", words: "reboot", icon: RESTART, last: Some("restart") },
    SystemEntry {
        action: SystemAction::ShutDown,
        title: "Shut down",
        words: "power off poweroff turn off halt",
        icon: POWER,
        last: Some("shut down"),
    },
    SystemEntry {
        action: SystemAction::EmptyTrash,
        title: trash_title(cfg!(windows)),
        words: "trash recycle bin delete",
        icon: TRASH,
        last: Some("empty it"),
    },
];

/// Lock, sleep, sign out, restart, shut down, empty the trash; `confirm` says whether the final ones ask first.
pub fn system(confirm: bool, query: &Query, memory: Memory) -> Vec<Item> {
    if query.mode != Mode::All {
        return Vec::new();
    }
    SYSTEM
        .iter()
        .filter_map(|entry| {
            let key = format!("system:{}", entry.action.id());
            let m = matched(&query.text, &key, memory, entry.title, &[entry.words])?;
            Some(Item {
                hits: m.hits,
                score: m.score,
                icon: Some(entry.icon),
                confirm: entry.last.filter(|_| confirm).map(|last| format!("Press Enter again to {last}")),
                ..Item::new(key, Kind::System, entry.title, "System", Action::new(entry.title, Do::System(entry.action)))
            })
        })
        .collect()
}

/// A calculation's result, first; Enter copies it.
pub fn calc(query: &Query, separators: Separators) -> Vec<Item> {
    if !matches!(query.mode, Mode::All | Mode::Calc) {
        return Vec::new();
    }
    let Some(value) = calculate(&query.text) else { return Vec::new() };
    let title = format!("= {}", pretty(value, separators));
    let copy = Action::new("Copy", Do::Copy(plain(value)));
    vec![Item { score: 10_000, icon: Some(CALC), ..Item::new("calc", Kind::Calc, title, &query.text, copy) }]
}

/// A web search engine: its id in the settings, its name, and its search page, the query appended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Engine {
    pub id: &'static str,
    pub label: &'static str,
    pub url: &'static str,
}

pub const ENGINES: [Engine; 7] = [
    Engine { id: "duckduckgo", label: "DuckDuckGo", url: "https://duckduckgo.com/?q=" },
    Engine { id: "google", label: "Google", url: "https://www.google.com/search?q=" },
    Engine { id: "bing", label: "Bing", url: "https://www.bing.com/search?q=" },
    Engine { id: "brave", label: "Brave Search", url: "https://search.brave.com/search?q=" },
    Engine { id: "qwant", label: "Qwant", url: "https://www.qwant.com/?q=" },
    Engine { id: "ecosia", label: "Ecosia", url: "https://www.ecosia.org/search?q=" },
    Engine { id: "startpage", label: "Startpage", url: "https://www.startpage.com/do/search?q=" },
];

/// The engine the settings name; DuckDuckGo when they name none that is known.
pub fn engine(id: Option<&str>) -> Engine {
    ENGINES.iter().find(|engine| Some(engine.id) == id).copied().unwrap_or(ENGINES[0])
}

/// Endings that make "report.pdf" a file name rather than an address, though some are domains too.
const FILE_ENDINGS: &[&str] = &[
    "app", "csv", "doc", "docx", "exe", "gif", "heic", "jpeg", "jpg", "js", "json", "md", "mov", "mp3", "mp4", "pdf", "png", "ppt", "pptx",
    "py", "rs", "svg", "ts", "txt", "webp", "xls", "xlsx", "zip",
];

/// The ending of the address `text` is ("com" of "example.com:8080/page"), if it is one: names
/// between dots, a last one of letters only, then maybe a port and a path.
fn address_ending(text: &str) -> Option<&str> {
    let (place, rest) = text.find(['/', '?', '#']).map_or((text, ""), |at| text.split_at(at));
    if rest.contains(char::is_whitespace) {
        return None;
    }
    let host = match place.rsplit_once(':') {
        Some((host, port)) if (1..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit()) => host,
        Some(_) => return None,
        None => place,
    };
    let (names, ending) = host.rsplit_once('.')?;
    let named = names.split('.').all(|name| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '-'));
    (named && ending.chars().count() >= 2 && ending.chars().all(char::is_alphabetic)).then_some(ending)
}

/// A link to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    /// Whether it was typed whole, with its "https://".
    pub typed: bool,
}

/// The https link `text` is: as typed, or a bare address ("example.com/page"); `None` otherwise.
pub fn as_link(text: &str) -> Option<Link> {
    let scheme = "https://";
    let typed = text.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme));
    if typed && text.len() > scheme.len() && !text.contains(char::is_whitespace) {
        return Some(Link { url: text.to_string(), typed: true });
    }
    let ending = address_ending(text)?.to_lowercase();
    (!FILE_ENDINGS.contains(&ending.as_str())).then(|| Link { url: format!("{scheme}{text}"), typed: false })
}

/// `text` as a part of a link: everything but letters, digits and `-_.!~*'()` percent-encoded.
pub fn encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// A link typed, and a web search: on `?`, or as the last resort for any text.
pub fn web(query: &Query, engine: Engine) -> Vec<Item> {
    let text = query.text.as_str();
    if text.is_empty() || !matches!(query.mode, Mode::All | Mode::Web) {
        return Vec::new();
    }
    let search = Item {
        score: if query.mode == Mode::Web { 10_000 } else { 1 },
        icon: Some(WEB),
        ..Item::new(
            "web",
            Kind::Web,
            format!("Search {} for “{text}”", engine.label),
            "Web",
            Action::new("Search", Do::Url(format!("{}{}", engine.url, encoded(text)))),
        )
    };
    let Some(link) = as_link(text).filter(|_| query.mode == Mode::All) else { return vec![search] };
    let title = link.url.strip_prefix("https://").unwrap_or(&link.url).to_string();
    let open = Item {
        // A bare address could still be a name being typed: above the files, below a good match.
        score: if link.typed { 9_000 } else { 450 },
        icon: Some(LINK),
        ..Item::new(format!("link:{}", link.url), Kind::Link, title, "Open in the browser", Action::new("Open", Do::Url(link.url)))
    };
    vec![open, search]
}

/// A command line after `>`, run in a terminal.
pub fn shell(query: &Query) -> Vec<Item> {
    if query.mode != Mode::Shell || query.text.is_empty() {
        return Vec::new();
    }
    let text = query.text.as_str();
    let run = Action::new("Run", Do::Run(text.to_string()));
    vec![Item {
        score: 10_000,
        icon: Some(SHELL),
        ..Item::new(format!("shell:{text}"), Kind::Shell, text, "Run in a new terminal window", run)
    }]
}

/// The separator a path uses: a backslash for Windows paths.
fn separator(path: &str) -> char {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    if drive || path.starts_with(r"\\") { '\\' } else { '/' }
}

fn file_item(hit: &Hit, text: &str, score: i64) -> Item {
    Item {
        hits: fuzzy(text, &hit.name).map(|m| m.hits).unwrap_or_default(),
        score,
        icon: Some(if hit.dir { FOLDER } else { FILE }),
        secondary: Some(Action::new("Show in folder", Do::Reveal(hit.path.clone()))),
        complete: hit.dir.then(|| format!("{}{}", hit.path, separator(&hit.path))),
        ..Item::new(
            format!("file:{}", hit.path),
            if hit.dir { Kind::Folder } else { Kind::File },
            &hit.name,
            &hit.folder,
            Action::new("Open", Do::Open(hit.path.clone())),
        )
    }
}

pub const FILES_SHOWN: u32 = 12;
pub const BROWSED: u32 = 30;

/// What a query asks the disk: it answers later than the other sources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// Files by name.
    Files(String),
    /// The folder a typed path points at.
    Browse(String),
}

impl Lookup {
    /// Files by name (from two characters typed, while `enabled`); a typed path lists its
    /// folder instead.
    pub fn of(query: &Query, enabled: bool) -> Option<Self> {
        match query.mode {
            Mode::Path => Some(Self::Browse(query.text.clone())),
            Mode::All if query.text.chars().count() >= 2 && enabled => Some(Self::Files(query.text.clone())),
            _ => None,
        }
    }

    /// The rows for what the disk answered: files below the apps and commands that match well,
    /// a folder's entries in the order they came.
    pub fn items(&self, hits: &[Hit]) -> Vec<Item> {
        let rows = hits.iter().zip(0..);
        match self {
            Self::Files(text) => rows.map(|(hit, i)| file_item(hit, text, 400 - i * 10)).collect(),
            Self::Browse(path) => {
                let last = path.rsplit(['/', '\\']).next().unwrap_or_default();
                rows.map(|(hit, i)| file_item(hit, last, 5_000 - i)).collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Query {
        Query::new(Mode::All, text)
    }

    /// Remembers nothing.
    fn forgetful(run: impl FnOnce(Memory)) {
        run(Memory { recent: &Recent::load(None), now: 0 });
    }

    fn app(id: &str, name: &str, keywords: &str) -> App {
        App { id: id.into(), name: name.into(), keywords: keywords.into(), detail: String::new() }
    }

    fn titles(items: &[Item]) -> Vec<&str> {
        items.iter().map(|item| item.title.as_str()).collect()
    }

    #[test]
    fn recognises_links_and_file_names_that_only_look_like_them() {
        assert_eq!(as_link("https://example.com/a b"), None);
        assert_eq!(as_link("https://example.com/x?y=1"), Some(Link { url: "https://example.com/x?y=1".into(), typed: true }));
        assert_eq!(as_link("github.com/anthropics"), Some(Link { url: "https://github.com/anthropics".into(), typed: false }));
        assert_eq!(as_link("sub.example.co.uk:8080?x#y").map(|link| link.typed), Some(false));
        for not in [
            "localhost:3000",
            "report.pdf",
            "REPORT.PDF",
            "notes",
            "https://",
            "example.com/a b",
            "a..com",
            "example.c0m",
            "example.com:port",
            ".com",
        ] {
            assert_eq!(as_link(not), None, "{not}");
        }
    }

    #[test]
    fn finds_apps_by_name_and_by_hidden_keywords() {
        let installed = [app("firefox", "Firefox", "Web Browser"), app("files", "Files", "File manager"), app("calc", "Calculator", "")];
        forgetful(|memory| {
            let mut found = apps(&installed, &all("fi"), memory);
            found.sort_by_key(|item| -item.score);
            assert_eq!(titles(&found), ["Files", "Firefox"]);
            assert_eq!((found[0].key.as_str(), &found[0].primary), ("app:files", &Action::new("Open", Do::Launch("files".into()))));
            assert_eq!(titles(&apps(&installed, &all("browser"), memory)), ["Firefox"]);
            assert!(apps(&installed, &Query::new(Mode::Web, "fi"), memory).is_empty());
            assert!(apps(&installed, &all(""), memory).is_empty(), "nothing typed, nothing remembered");
        });
    }

    #[test]
    fn shows_remembered_apps_before_anything_is_typed() {
        let installed = [app("firefox", "Firefox", ""), app("files", "Files", "")];
        let mut recent = Recent::load(None);
        recent.note("app:firefox", 5);
        assert_eq!(titles(&apps(&installed, &all(""), Memory { recent: &recent, now: 5 })), ["Firefox"]);
    }

    fn listed() -> Vec<CommandInfo> {
        vec![
            CommandInfo {
                id: "clipboard.history".into(),
                label: "Clipboard history",
                description: "Pick a copied text",
                icon: "",
                shortcut: Some("Super+Shift+KeyB".into()),
            },
            CommandInfo { id: "a.b".into(), label: "Do it", description: "", icon: LOCK, shortcut: None },
            CommandInfo { id: "palette.open".into(), label: "Command palette", description: "", icon: "", shortcut: None },
        ]
    }

    #[test]
    fn lists_the_apps_commands_its_settings_and_quitting_but_not_itself() {
        forgetful(|memory| {
            let search = |text: &str| commands(&listed(), "palette.open", &all(text), memory);
            let found = search("do it");
            assert_eq!(
                (found[0].shortcut.as_deref(), found[0].icon, &found[0].primary.run),
                (None, Some(LOCK), &Do::Command("a.b".into()))
            );
            let history = search("clipboard");
            assert_eq!((history[0].shortcut.as_deref(), history[0].icon), (Some("Super+Shift+KeyB"), None));
            assert_eq!(history[0].primary, Action::new("Run", Do::Command("clipboard.history".into())));
            assert_eq!((search("settings")[0].primary.run.clone(), search("quit")[0].primary.run.clone()), (Do::Settings, Do::Quit));
            assert!(!titles(&search("palette")).contains(&"Command palette"));
            let own = search("ain");
            assert!(titles(&own).contains(&"AiN settings") && titles(&own).contains(&"Do it"), "the app's name finds all of its own");
            assert_eq!(own.len(), 4);
            assert!(commands(&listed(), "palette.open", &Query::new(Mode::Web, "quit"), memory).is_empty());
        });
    }

    #[test]
    fn asks_before_the_final_system_actions_only_when_the_settings_say_so() {
        forgetful(|memory| {
            let shut = system(true, &all("shut"), memory);
            assert_eq!((shut[0].title.as_str(), shut[0].confirm.as_deref()), ("Shut down", Some("Press Enter again to shut down")));
            assert_eq!((shut[0].key.as_str(), &shut[0].primary.run), ("system:shutDown", &Do::System(SystemAction::ShutDown)));
            assert_eq!(system(false, &all("shut"), memory)[0].confirm, None);
            assert_eq!(system(true, &all("lock"), memory)[0].confirm, None);
            assert_eq!(titles(&system(true, &all("reboot"), memory)), ["Restart"]);
            assert!(system(true, &Query::new(Mode::Shell, "lock"), memory).is_empty());
        });
    }

    #[test]
    fn names_things_as_each_system_does() {
        assert_eq!([trash_title(true), trash_title(false)], ["Empty the Recycle Bin", "Empty the Trash"]);
    }

    #[test]
    fn works_out_a_calculation_first_and_copies_its_result() {
        let english = Separators::of("en-US");
        let found = calc(&all("12 * (3 + 4)"), english);
        assert_eq!((found[0].title.as_str(), found[0].subtitle.as_str(), found[0].score), ("= 84", "12 * (3 + 4)", 10_000));
        assert_eq!(found[0].primary, Action::new("Copy", Do::Copy("84".into())));
        let french = calc(&Query::new(Mode::Calc, "2469 / 2"), Separators::of("fr-FR"));
        assert_eq!((french[0].title.as_str(), &french[0].primary.run), ("= 1\u{202f}234,5", &Do::Copy("1234.5".into())));
        assert!(calc(&all("firefox"), english).is_empty() && calc(&Query::new(Mode::Web, "1 + 1"), english).is_empty());
    }

    #[test]
    fn searches_the_chosen_engine_and_duckduckgo_when_it_is_unknown() {
        assert_eq!((engine(Some("qwant")).label, engine(Some("altavista")).id, engine(None).id), ("Qwant", "duckduckgo", "duckduckgo"));
        let found = web(&Query::new(Mode::Web, "café crème"), engine(Some("qwant")));
        assert_eq!(found[0].primary, Action::new("Search", Do::Url("https://www.qwant.com/?q=caf%C3%A9%20cr%C3%A8me".into())));
        assert_eq!((found[0].title.as_str(), found[0].score), ("Search Qwant for “café crème”", 10_000));
        assert_eq!(web(&all("tea"), engine(None))[0].score, 1, "the last resort");
        assert_eq!(encoded("a&b=c d/é!"), "a%26b%3Dc%20d%2F%C3%A9!");
        assert!(web(&all(""), engine(None)).is_empty() && web(&Query::new(Mode::Shell, "tea"), engine(None)).is_empty());
    }

    #[test]
    fn opens_a_link_as_typed_above_a_bare_address_and_only_links_when_searching_everything() {
        let qwant = engine(Some("qwant"));
        let typed = web(&all("https://example.com/a"), qwant);
        let bare = web(&all("example.com/a"), qwant);
        assert_eq!((typed[0].title.as_str(), typed[0].score, bare[0].score), ("example.com/a", 9_000, 450));
        assert_eq!(bare[0].primary.run, Do::Url("https://example.com/a".into()));
        assert_eq!(bare.iter().map(|item| item.kind).collect::<Vec<_>>(), [Kind::Link, Kind::Web]);
        assert_eq!(web(&Query::new(Mode::Web, "example.com"), qwant).iter().map(|item| item.kind).collect::<Vec<_>>(), [Kind::Web]);
    }

    #[test]
    fn runs_a_command_line_only_after_its_prefix() {
        let found = shell(&Query::new(Mode::Shell, "echo hi"));
        assert_eq!((found[0].title.as_str(), &found[0].primary), ("echo hi", &Action::new("Run", Do::Run("echo hi".into()))));
        assert!(shell(&Query::new(Mode::Shell, "")).is_empty() && shell(&all("echo hi")).is_empty());
    }

    fn hit(path: &str, name: &str, folder: &str, dir: bool) -> Hit {
        Hit { path: path.into(), name: name.into(), folder: folder.into(), dir }
    }

    #[test]
    fn searches_files_from_two_characters_and_browses_a_typed_path() {
        assert_eq!(Lookup::of(&all("d"), true), None);
        assert_eq!(Lookup::of(&all("docu"), true), Some(Lookup::Files("docu".into())));
        assert_eq!(Lookup::of(&all("docu"), false), None);
        assert_eq!(Lookup::of(&Query::new(Mode::Path, "~/Doc"), false), Some(Lookup::Browse("~/Doc".into())));
        assert_eq!(Lookup::of(&Query::new(Mode::Web, "docu"), true), None);

        let folder = hit("/home/me/Documents", "Documents", "~", true);
        let report = hit("/home/me/report.pdf", "report.pdf", "~", false);
        let found = Lookup::Files("docu".into()).items(&[folder, report]);
        assert_eq!(
            (found[0].kind, found[0].title.as_str(), found[0].complete.as_deref()),
            (Kind::Folder, "Documents", Some("/home/me/Documents/"))
        );
        assert_eq!((found[0].hits.as_slice(), found[0].score, found[1].score), (&[0, 1, 2, 3][..], 400, 390));
        assert_eq!(found[1].primary, Action::new("Open", Do::Open("/home/me/report.pdf".into())));
        assert_eq!(found[1].secondary, Some(Action::new("Show in folder", Do::Reveal("/home/me/report.pdf".into()))));
        assert_eq!((found[1].kind, found[1].complete.as_deref(), found[1].icon), (Kind::File, None, Some(FILE)));
    }

    #[test]
    fn completes_windows_paths_with_a_backslash() {
        let me = hit("C:\\Users\\me", "me", "C:\\Users", true);
        let found = Lookup::Browse("C:\\Users\\m".into()).items(&[me]);
        assert_eq!((found[0].complete.as_deref(), found[0].hits.as_slice(), found[0].score), (Some("C:\\Users\\me\\"), &[0][..], 5_000));
        let share = hit("\\\\nas\\media", "media", "\\\\nas", true);
        assert_eq!(Lookup::Browse("\\\\nas\\".into()).items(&[share])[0].complete.as_deref(), Some("\\\\nas\\media\\"));
        assert!(Lookup::Browse("~/".into()).items(&[]).is_empty());
    }

    #[test]
    fn marks_no_letters_of_a_file_found_by_a_part_of_its_path() {
        let found = Lookup::Files("zz".into()).items(&[hit("/a/b.txt", "b.txt", "/a", false)]);
        assert_eq!((found[0].kind, found[0].hits.is_empty(), found[0].complete.as_deref()), (Kind::File, true, None));
    }
}
