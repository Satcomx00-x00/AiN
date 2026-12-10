//! The settings as the app uses them: read from whatever `settings.json` holds, keeping every
//! valid part and filling the rest with defaults, so a file from any version still loads.

use std::collections::BTreeMap;

use ain_core::notifications::NotificationSettings;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::theme::parse_hex;

/// Low profile, normal or large: scales the pill and what it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PillSize {
    Low,
    #[default]
    Normal,
    Large,
}

impl PillSize {
    pub const ALL: [Self; 3] = [Self::Low, Self::Normal, Self::Large];

    pub fn id(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::Large => "large",
        }
    }
}

/// Where every widget goes. Widgets not listed anywhere are not loaded.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Layout {
    /// Spots on the collapsed pill. Each is a priority list: the first widget with something to say wins.
    pub glance: Glances,
    /// Tabs of the open pill, in order.
    pub tabs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Glances {
    pub left: Vec<String>,
    pub right: Vec<String>,
}

impl Layout {
    /// Every widget id the layout places, each once.
    pub fn placed(&self) -> Vec<String> {
        unique(self.glance.left.iter().chain(&self.glance.right).chain(&self.tabs).cloned())
    }
}

/// The default placement, used until the user changes it in Settings.
pub fn default_layout() -> Layout {
    let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect();
    Layout {
        glance: Glances {
            left: ids(&["clock"]),
            // Priority order, first with something to show wins: dictation, a transcript, reading, a
            // correction or a conversation in progress, a volume change pops up briefly, mic/camera
            // use stays visible, then a running timer, what's playing, and CPU load.
            right: ids(&[
                "dictation",
                "transcript",
                "tts",
                "spelling",
                "persona",
                "cockpit",
                "volume",
                "privacy",
                "timer",
                "media",
                "stats",
            ]),
        },
        tabs: ids(&[
            "media",
            "clock",
            "timer",
            "volume",
            "clipboard",
            "stats",
            "privacy",
            "dictation",
            "transcript",
            "tts",
            "spelling",
            "persona",
            "cockpit",
            "notifications",
        ]),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct General {
    /// Hover time before the island opens, in ms.
    pub open_delay: u32,
    /// Grace time before it closes after the pointer leaves, in ms.
    pub close_delay: u32,
    /// Width of the folded pill at the Normal size, in px (a hardware notch sets its own).
    pub pill_width: u32,
    pub pill_size: PillSize,
    /// The pill style's id: how the folded island looks.
    pub style: String,
    /// How round the pill's bottom corners are, in % of fully round.
    pub pill_curve: u32,
    /// Built-in color theme; it gives the text and status colors.
    pub theme: String,
    /// Background of the pill and the open island, "#rrggbb".
    pub pill_color: String,
    /// Buttons, progress bars and highlights, "#rrggbb".
    pub accent_color: String,
    /// The startup animation's id, or "none".
    pub greeting: String,
    /// How long the cursor must rest at the top center to show a hidden pill, in ms.
    pub reveal_delay: u32,
}

impl Default for General {
    fn default() -> Self {
        Self {
            open_delay: 140,
            close_delay: 260,
            pill_width: 200,
            pill_size: PillSize::Normal,
            style: "pill".into(),
            pill_curve: 100,
            theme: "island".into(),
            pill_color: "#000000".into(),
            accent_color: "#0a84ff".into(),
            greeting: "hello".into(),
            reveal_delay: 500,
        }
    }
}

/// A whole number setting's limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub min: u32,
    pub max: u32,
    pub step: u32,
}

pub const DELAY_RANGE: Range = Range { min: 0, max: 1000, step: 20 };
pub const REVEAL_RANGE: Range = Range { min: 100, max: 2000, step: 100 };
pub const WIDTH_RANGE: Range = Range { min: 120, max: 480, step: 10 };
pub const CURVE_RANGE: Range = Range { min: 0, max: 100, step: 5 };

/// The style that keeps the pill hidden until the cursor rests on its spot.
pub const HIDDEN_STYLE: &str = "hidden";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    pub version: u32,
    pub layout: Layout,
    pub general: General,
    /// Raw option values per widget id; each widget reads its own.
    pub options: BTreeMap<String, Map<String, Value>>,
    /// Shortcut per command id; `None` turns it off. Commands not listed use their default.
    pub shortcuts: BTreeMap<String, Option<String>>,
    /// Widgets the stored layout already knows about; any other in the default layout is new, and gets added.
    pub seen: Vec<String>,
    /// AI providers every AI feature may use instead of its model on this computer; read by the core.
    pub providers: Vec<Value>,
    /// How notifications show, and which are kept quiet; the core's notification center reads them too.
    pub notifications: NotificationSettings,
}

impl Default for Settings {
    fn default() -> Self {
        let layout = default_layout();
        Self {
            version: 1,
            seen: layout.placed(),
            layout,
            general: General::default(),
            options: BTreeMap::new(),
            shortcuts: BTreeMap::new(),
            providers: Vec::new(),
            notifications: NotificationSettings::default(),
        }
    }
}

/// Settings saved before `seen` existed knew these widgets.
const FIRST_SEEN: [&str; 8] = ["clock", "timer", "clipboard", "stats", "media", "volume", "privacy", "screenshot"];

fn unique(ids: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// A style's, widget's or startup animation's id: 2–32 lowercase letters, digits or dashes, starting with a letter.
pub fn is_id(id: &str) -> bool {
    (2..=32).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Adds widgets that are new since the layout was saved, where the default layout puts them: a
/// glance spot at its default rank, a tab at the end. Widgets the user removed stay removed.
pub fn adopt(layout: Layout, fallback: &Layout, seen: &[String]) -> Layout {
    let fresh: Vec<String> = fallback.placed().into_iter().filter(|id| !seen.contains(id)).collect();
    if fresh.is_empty() {
        return layout;
    }
    let merge = |mine: Vec<String>, theirs: &[String], at_rank: bool| {
        let mut out: Vec<String> = mine.into_iter().filter(|id| !fresh.contains(id)).collect();
        for (rank, id) in theirs.iter().enumerate() {
            if fresh.contains(id) {
                let at = if at_rank { rank.min(out.len()) } else { out.len() };
                out.insert(at, id.clone());
            }
        }
        out
    };
    Layout {
        glance: Glances {
            left: merge(layout.glance.left, &fallback.glance.left, true),
            right: merge(layout.glance.right, &fallback.glance.right, true),
        },
        tabs: merge(layout.tabs, &fallback.tabs, false),
    }
}

fn ids(value: Option<&Value>) -> Option<Vec<String>> {
    let list = value?.as_array()?;
    list.iter().map(|id| id.as_str().map(str::to_string)).collect::<Option<Vec<_>>>().map(unique)
}

fn read_layout(raw: &Value) -> Option<Layout> {
    let layout = raw.get("layout")?;
    let glance = layout.get("glance")?;
    Some(Layout { glance: Glances { left: ids(glance.get("left"))?, right: ids(glance.get("right"))? }, tabs: ids(layout.get("tabs"))? })
}

fn read_general(raw: &Value) -> General {
    let fallback = General::default();
    let Some(general) = raw.get("general").and_then(Value::as_object) else { return fallback };
    let within = |key: &str, range: Range, fallback: u32| {
        general
            .get(key)
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| (range.min..=range.max).contains(n))
            .unwrap_or(fallback)
    };
    let text = |key: &str| general.get(key).and_then(Value::as_str);
    let color = |key: &str, fallback: String| text(key).filter(|c| parse_hex(c).is_some()).map_or(fallback, str::to_ascii_lowercase);
    // Settings saved before pill styles had `autoHide: true` for what is now the Hidden style.
    let legacy_style = (general.get("autoHide") == Some(&Value::Bool(true))).then(|| HIDDEN_STYLE.to_string());
    General {
        open_delay: within("openDelay", DELAY_RANGE, fallback.open_delay),
        close_delay: within("closeDelay", DELAY_RANGE, fallback.close_delay),
        pill_width: within("pillWidth", WIDTH_RANGE, fallback.pill_width),
        pill_size: PillSize::ALL.into_iter().find(|size| text("pillSize") == Some(size.id())).unwrap_or(fallback.pill_size),
        style: text("style").filter(|id| is_id(id)).map(str::to_string).or(legacy_style).unwrap_or(fallback.style),
        pill_curve: within("pillCurve", CURVE_RANGE, fallback.pill_curve),
        theme: text("theme").filter(|id| !id.is_empty()).map_or(fallback.theme, str::to_string),
        pill_color: color("pillColor", fallback.pill_color),
        accent_color: color("accentColor", fallback.accent_color),
        greeting: text("greeting").filter(|id| is_id(id)).map_or(fallback.greeting, str::to_string),
        reveal_delay: within("revealDelay", REVEAL_RANGE, fallback.reveal_delay),
    }
}

impl Settings {
    /// Reads whatever is stored, keeping every valid part and filling the rest with defaults.
    pub fn parse(raw: &Value) -> Self {
        let fallback = default_layout();
        let stored_layout = read_layout(raw);
        // No stored layout means the default one, which already has everything.
        let seen = ids(raw.get("seen")).unwrap_or_else(|| {
            if stored_layout.is_some() { FIRST_SEEN.iter().map(|id| id.to_string()).collect() } else { fallback.placed() }
        });
        let layout = adopt(stored_layout.unwrap_or_else(|| fallback.clone()), &fallback, &seen);
        let options = raw
            .get("options")
            .and_then(Value::as_object)
            .map(|all| all.iter().filter_map(|(id, values)| Some((id.clone(), values.as_object()?.clone()))).collect::<BTreeMap<_, _>>());
        let shortcuts = raw.get("shortcuts").and_then(Value::as_object).map(|all| {
            all.iter()
                .filter_map(|(id, shortcut)| match shortcut {
                    Value::Null => Some((id.clone(), None)),
                    Value::String(keys) if !keys.is_empty() => Some((id.clone(), Some(keys.clone()))),
                    _ => None,
                })
                .collect::<BTreeMap<_, _>>()
        });
        Self {
            version: 1,
            seen: unique(seen.into_iter().chain(fallback.placed())),
            layout,
            general: read_general(raw),
            options: options.unwrap_or_default(),
            shortcuts: shortcuts.unwrap_or_default(),
            providers: raw.get("providers").and_then(Value::as_array).cloned().unwrap_or_default(),
            notifications: NotificationSettings::parse(raw.get("notifications").unwrap_or(&Value::Null), &NotificationSettings::default()),
        }
    }

    /// What is saved: the same shape `parse` reads.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }

    /// One widget's saved option.
    pub fn option(&self, widget: &str, key: &str) -> Option<&Value> {
        self.options.get(widget)?.get(key)
    }

    pub fn text(&self, widget: &str, key: &str) -> Option<&str> {
        self.option(widget, key)?.as_str()
    }

    pub fn flag(&self, widget: &str, key: &str, fallback: bool) -> bool {
        self.option(widget, key).and_then(Value::as_bool).unwrap_or(fallback)
    }

    pub fn number(&self, widget: &str, key: &str, fallback: f64) -> f64 {
        self.option(widget, key).and_then(Value::as_f64).unwrap_or(fallback)
    }

    /// Sets one widget's option.
    pub fn set_option(&mut self, widget: &str, key: &str, value: Value) {
        self.options.entry(widget.to_string()).or_default().insert(key.to_string(), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_stored_is_the_defaults() {
        for raw in [Value::Null, json!("nonsense"), json!({})] {
            assert_eq!(Settings::parse(&raw), Settings::default());
        }
    }

    #[test]
    fn round_trips_what_it_saves() {
        let mut settings = Settings::default();
        settings.general.pill_size = PillSize::Large;
        settings.general.style = "sliver".into();
        settings.layout.tabs = vec!["stats".into(), "clock".into()];
        settings.set_option("clock", "format", json!("24"));
        settings.shortcuts.insert("clipboard.history".into(), None);
        settings.shortcuts.insert("dictation.toggle".into(), Some("Super+KeyD".into()));
        settings.providers = vec![json!({ "id": "lab", "name": "Lab", "baseUrl": "http://10.0.0.2:8000/v1" })];
        settings.notifications.format = "toast".into();
        settings.notifications.muted = vec!["timer".into()];
        assert_eq!(Settings::parse(&settings.to_value()), settings);
        assert_eq!(settings.to_value()["general"]["pillSize"], "large");
    }

    #[test]
    fn keeps_valid_parts_and_defaults_the_rest() {
        let parsed = Settings::parse(&json!({
            "general": { "openDelay": 200, "closeDelay": 5000, "pillSize": "huge", "pillColor": "#FFAA00", "accentColor": "blue", "style": "Bad Id" },
            "options": { "clock": { "seconds": false }, "broken": 3 },
            "shortcuts": { "a.b": "Super+KeyB", "c.d": null, "e.f": 4, "g.h": "" },
        }));
        let fallback = General::default();
        assert_eq!(parsed.general.open_delay, 200);
        assert_eq!(parsed.general.close_delay, fallback.close_delay);
        assert_eq!(parsed.general.pill_size, PillSize::Normal);
        assert_eq!(parsed.general.pill_color, "#ffaa00");
        assert_eq!(parsed.general.accent_color, fallback.accent_color);
        assert_eq!(parsed.general.style, "pill");
        assert!(!parsed.flag("clock", "seconds", true) && !parsed.options.contains_key("broken"));
        assert_eq!(parsed.shortcuts.len(), 2);
    }

    #[test]
    fn an_old_auto_hide_is_the_hidden_style() {
        assert_eq!(Settings::parse(&json!({ "general": { "autoHide": true } })).general.style, HIDDEN_STYLE);
        assert_eq!(Settings::parse(&json!({ "general": { "autoHide": true, "style": "solo" } })).general.style, "solo");
    }

    #[test]
    fn new_widgets_join_a_stored_layout_and_removed_ones_stay_out() {
        // Saved before `seen` existed, without the clipboard tab (removed) and knowing nothing of dictation.
        let parsed = Settings::parse(&json!({
            "layout": { "glance": { "left": ["clock"], "right": ["timer", "stats"] }, "tabs": ["clock", "stats", "stats"] },
        }));
        assert_eq!(
            parsed.layout.tabs,
            ["clock", "stats", "dictation", "transcript", "tts", "spelling", "persona", "cockpit", "notifications"]
        );
        assert_eq!(parsed.layout.glance.right, ["dictation", "transcript", "tts", "spelling", "persona", "cockpit", "timer", "stats"]);
        assert!(parsed.seen.contains(&"clipboard".to_string()) && parsed.seen.contains(&"persona".to_string()));
        // Saved again, nothing more is added.
        assert_eq!(Settings::parse(&parsed.to_value()).layout, parsed.layout);
    }

    #[test]
    fn ids_are_short_lowercase_words() {
        for ok in ["hello", "my-wave", "a1"] {
            assert!(is_id(ok), "{ok}");
        }
        for bad in ["", "a", "Wave", "1wave", "-wave", "wa ve"] {
            assert!(!is_id(bad), "{bad}");
        }
    }
}
