//! Finding a setting by what it's called or what it does, wherever it lives in Settings.

use super::{Section, shortcuts};
use crate::widget::Meta;

/// A setting to find: its name and hint, where it is (shown as a path), and where to go for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub label: String,
    /// "" for none.
    pub hint: String,
    /// Where it lives, as the user would follow it: "Widgets › Dictation".
    pub place: String,
    /// The place to open: a section ("general") or a widget ("widgets:dictation").
    pub target: String,
    /// The row to bring into view there, by its label; none for a whole page.
    pub field: Option<String>,
    /// Other words it's found by.
    pub keywords: String,
}

/// At most this many results: past that, the words typed are too vague to scan anyway.
pub const MAX_RESULTS: usize = 40;

/// `text` in lower case, without its accents.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            let plain = match c {
                'à'..='å' | 'À'..='Å' => 'a',
                'ç' | 'Ç' => 'c',
                'è'..='ë' | 'È'..='Ë' => 'e',
                'ì'..='ï' | 'Ì'..='Ï' => 'i',
                'ñ' | 'Ñ' => 'n',
                'ò'..='ö' | 'Ò'..='Ö' => 'o',
                'ù'..='ü' | 'Ù'..='Ü' => 'u',
                'ý' | 'ÿ' | 'Ý' => 'y',
                // Combining marks, when the text came decomposed.
                '\u{300}'..='\u{36f}' => return None,
                other => other,
            };
            Some(plain)
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// The entries with every word of `query` in their name, hint, place or keywords, best first: names
/// that start with the query, then names that hold it, then the rest, each in their given order.
pub fn search<'a>(query: &str, entries: &'a [Entry]) -> Vec<&'a Entry> {
    let folded = fold(query);
    let words: Vec<&str> = folded.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let whole = folded.trim();
    let rank = |entry: &Entry| {
        let label = fold(&entry.label);
        if label.starts_with(whole) {
            0
        } else if label.contains(whole) {
            1
        } else {
            2
        }
    };
    let mut found: Vec<(u8, &Entry)> = entries
        .iter()
        .filter(|entry| {
            let text = fold(&format!("{} {} {} {}", entry.label, entry.hint, entry.place, entry.keywords));
            words.iter().all(|word| text.contains(word))
        })
        .map(|entry| (rank(entry), entry))
        .collect();
    // Stable: equals keep their given order.
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().take(MAX_RESULTS).map(|(_, entry)| entry).collect()
}

/// What the results' page says above them.
pub fn lead(found: usize, query: &str) -> String {
    let shown = query.trim();
    match found {
        0 => format!("Nothing matches “{shown}”. Try another word, or pick a section on the left."),
        1 => format!("1 result for “{shown}”"),
        many => format!("{many} results for “{shown}”"),
    }
}

/// A setting's name, what it does, and other words for it.
type Row = (&'static str, &'static str, &'static str);

/// Settings the sections draw themselves.
const SEARCHABLE: &[(Section, &[Row])] = &[
    (
        Section::General,
        &[
            ("Launch at login", "Starts AiN when you sign in", "startup boot autostart windows"),
            ("Screen", "Which screen the pill sits on", "monitor display multi-screen second external primary"),
            ("Open delay", "How long the pointer rests on the pill before the island opens", "hover speed"),
            ("Close delay", "How long the island stays open once the pointer leaves it", "hover speed"),
            ("Hide the pill", "Show the pill only at the top center of the screen", "hidden auto-hide games"),
            ("Accept any certificate", "Trust self-signed or internal servers", "tls ssl https certificate proxy insecure"),
            ("Models source", "Get models from a folder or a server without internet", "offline mirror air-gapped usb download"),
            ("Quit AiN", "Closes the island and this window", "exit close stop"),
        ],
    ),
    (
        Section::Appearance,
        &[
            ("Pill style", "How the pill looks", "notch hidden"),
            ("Size", "Low profile, Normal or Large", "pill size scale"),
            ("Pill width", "At the Normal size", "wide"),
            ("Corner curve", "From square corners to a full pill", "radius round"),
            ("Theme", "The island's colors", "dark light palette"),
            ("Pill color", "The island's background", "colour background"),
            ("Accent color", "Buttons, progress and highlights", "colour"),
            ("Startup animation", "Played on the island when AiN starts", "greeting hello intro"),
        ],
    ),
    (
        Section::Layout,
        &[
            ("Width", "The pill's width at the Normal size", "layout size"),
            ("Per side", "How many widgets each end of the pill shows side by side", "layout left right priority order glance"),
        ],
    ),
    (
        Section::Notifications,
        &[
            ("Show as", "In the pill, as a bubble or as a corner toast", "popup toast bubble corner format"),
            ("Duration", "How long one shows", "time seconds sticky"),
            ("Time remaining bar", "A thin line that empties until the notification leaves", "progress countdown timer lifetime"),
            ("Animation", "How they come and go", "motion slide fade"),
            ("Do not disturb", "Notifications go to the history without showing", "dnd quiet silence focus"),
            ("Larger text", "Easier to read at a glance", "accessibility size"),
        ],
    ),
    (
        Section::Providers,
        &[("Add a provider", "An online service or your own OpenAI-compatible server", "openai groq api key token server")],
    ),
    (
        Section::About,
        &[
            ("Updates", "Check for and install new versions", "version upgrade"),
            ("Reset all settings", "Puts every setting back to its default", "defaults factory"),
        ],
    ),
];

/// Everything search can find: the sections' settings, the shortcuts, and every widget with its options.
pub fn entries(widgets: &[Meta]) -> Vec<Entry> {
    let sections = SEARCHABLE.iter().flat_map(|(section, rows)| {
        rows.iter().map(|&(label, hint, keywords)| Entry {
            label: label.into(),
            hint: hint.into(),
            place: section.label().into(),
            target: section.id().into(),
            field: Some(label.into()),
            keywords: keywords.into(),
        })
    });
    let keys = widgets.iter().flat_map(|widget| {
        widget.commands.iter().map(|command| Entry {
            label: command.label.into(),
            hint: command.description.into(),
            place: Section::Shortcuts.label().into(),
            target: Section::Shortcuts.id().into(),
            field: Some(shortcuts::title(command, widget)),
            keywords: format!("shortcut keys {}", widget.label),
        })
    });
    let pages = widgets.iter().flat_map(|widget| {
        let target = format!("widgets:{}", widget.id);
        let page = Entry {
            label: widget.label.into(),
            hint: widget.description.into(),
            place: Section::Widgets.label().into(),
            target: target.clone(),
            field: None,
            keywords: "widget".into(),
        };
        let options = widget.options.iter().map(move |field| Entry {
            label: field.label.into(),
            hint: field.hint.into(),
            place: format!("{} › {}", Section::Widgets.label(), widget.label),
            target: target.clone(),
            field: Some(field.label.into()),
            keywords: String::new(),
        });
        std::iter::once(page).chain(options)
    });
    sections.chain(keys).chain(pages).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{settings::parse_target, widget::CATALOGUE};

    fn entry(label: &str, hint: &str, place: &str, target: &str, keywords: &str) -> Entry {
        Entry { label: label.into(), hint: hint.into(), place: place.into(), target: target.into(), field: None, keywords: keywords.into() }
    }

    fn sample() -> Vec<Entry> {
        vec![
            entry("Close delay", "How long the island stays open", "General", "general", ""),
            entry("Open delay", "How long the pointer rests", "General", "general", ""),
            entry("Launch at login", "Starts AiN when you sign in", "General", "general", "autostart boot"),
            entry("Model folder", "Where the model is kept", "Widgets › Dictation", "widgets:dictation", ""),
            entry("Délai", "", "Général", "general", ""),
        ]
    }

    fn labels(query: &str) -> Vec<String> {
        search(query, &sample()).into_iter().map(|entry| entry.label.clone()).collect()
    }

    #[test]
    fn finds_nothing_for_nothing_typed() {
        assert!(labels("").is_empty());
        assert!(labels("   ").is_empty());
    }

    #[test]
    fn puts_names_that_start_with_the_words_first_then_names_holding_them_then_the_rest() {
        assert_eq!(labels("open"), ["Open delay", "Close delay"]);
        assert_eq!(labels("delay"), ["Close delay", "Open delay"]);
    }

    #[test]
    fn needs_every_word_found_in_the_name_hint_place_or_other_words_whatever_the_case() {
        assert_eq!(labels("DICTATION folder"), ["Model folder"]);
        assert_eq!(labels("autostart"), ["Launch at login"]);
        assert!(labels("open nothing").is_empty());
    }

    #[test]
    fn ignores_accents() {
        assert_eq!(labels("delai"), ["Délai"]);
        assert_eq!(labels("DÉLAI"), ["Délai"]);
        assert_eq!(fold("De\u{301}lai"), "delai", "decomposed accents too");
    }

    #[test]
    fn stops_at_a_screenful() {
        let many: Vec<Entry> = (0..MAX_RESULTS + 10).map(|i| entry(&format!("Item {i}"), "", "X", "x", "")).collect();
        assert_eq!(search("item", &many).len(), MAX_RESULTS);
    }

    #[test]
    fn says_how_many_were_found() {
        assert_eq!(lead(1, " delay "), "1 result for “delay”");
        assert_eq!(lead(3, "delay"), "3 results for “delay”");
        assert!(lead(0, "zzz").starts_with("Nothing matches “zzz”."));
    }

    #[test]
    fn every_entry_leads_to_a_place_that_exists() {
        let all = entries(CATALOGUE);
        for entry in &all {
            assert!(parse_target(&entry.target).is_some(), "{} → {}", entry.label, entry.target);
            assert!(!entry.label.is_empty() && !entry.place.is_empty(), "{}", entry.target);
        }
        for section in [Section::General, Section::Appearance, Section::Layout, Section::Notifications, Section::Providers, Section::About]
        {
            assert!(all.iter().any(|entry| entry.target == section.id()), "{}", section.id());
        }
    }

    #[test]
    fn finds_sections_settings_shortcuts_and_widgets_with_their_options() {
        let all = entries(CATALOGUE);
        let first = |query: &str| search(query, &all).first().map(|entry| (entry.target.clone(), entry.field.clone()));
        assert_eq!(first("autostart"), Some(("general".into(), Some("Launch at login".into()))));
        assert_eq!(first("monitor"), Some(("general".into(), Some("Screen".into()))));
        assert_eq!(first("per side"), Some(("layout".into(), Some("Per side".into()))));
        assert_eq!(first("clock"), Some(("widgets:clock".into(), None)));
        let shortcut = search("shortcut keys", &all);
        assert!(!shortcut.is_empty() && shortcut.iter().all(|entry| entry.target == "shortcuts"));
        let clock = CATALOGUE.iter().find(|meta| meta.id == "clock").and_then(|meta| meta.options.first());
        if let Some(option) = clock {
            assert!(search(option.label, &all).iter().any(|entry| entry.target == "widgets:clock" && entry.place == "Widgets › Clock"));
        }
    }
}
