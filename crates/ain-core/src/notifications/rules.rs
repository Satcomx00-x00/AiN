//! The user's rules for notifications (`settings.notifications`): how they show, for how long, do
//! not disturb, and each source on or off.

use serde::Serialize;
use serde_json::Value;

use super::Urgency;
use crate::toasts::Corner;

/// Where bubbles go: under the pill, or beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Animation {
    Slide,
    Fade,
    Pop,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    Fast,
    Normal,
    Slow,
}

impl Side {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];

    pub fn id(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }
}

impl Animation {
    pub const ALL: [Self; 4] = [Self::Slide, Self::Fade, Self::Pop, Self::None];

    pub fn id(self) -> &'static str {
        match self {
            Self::Slide => "slide",
            Self::Fade => "fade",
            Self::Pop => "pop",
            Self::None => "none",
        }
    }
}

impl Speed {
    pub const ALL: [Self; 3] = [Self::Fast, Self::Normal, Self::Slow];

    pub fn id(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Normal => "normal",
            Self::Slow => "slow",
        }
    }

    /// The animation's length, in ms.
    pub fn ms(self) -> u64 {
        match self {
            Self::Fast => 180,
            Self::Normal => 300,
            Self::Slow => 500,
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

pub const SECONDS_RANGE: Range = Range { min: 2, max: 15, step: 1 };
pub const MAX_RANGE: Range = Range { min: 1, max: 5, step: 1 };
/// Most notifications the history keeps; the oldest go first.
pub const HISTORY: usize = 50;
/// How notifications show until the user picks another way.
pub const DEFAULT_FORMAT: &str = "bubble";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationSettings {
    /// "pill", "bubble", "toast", or a notifier's id (from a plugin file).
    pub format: String,
    pub corner: Corner,
    pub side: Side,
    /// How long one shows, in s, unless `sticky`.
    pub seconds: u32,
    /// Shown until closed.
    pub sticky: bool,
    /// A thin bar along the bottom shows the time left before it leaves.
    pub bar: bool,
    /// Most on screen at once (bubbles and toasts); older ones leave.
    pub max: u32,
    pub actions: bool,
    pub large_text: bool,
    pub animation: Animation,
    pub speed: Speed,
    /// Do not disturb, now.
    pub quiet: bool,
    /// Do not disturb every day between `from` and `to` ("HH:MM", local time).
    pub schedule: bool,
    pub from: String,
    pub to: String,
    /// Urgent ones show even in do not disturb.
    pub urgent: bool,
    /// Sources turned off: their notifications are dropped.
    pub muted: Vec<String>,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            format: DEFAULT_FORMAT.into(),
            corner: Corner::TopRight,
            side: Side::Center,
            seconds: 5,
            sticky: false,
            bar: true,
            max: 3,
            actions: true,
            large_text: false,
            animation: Animation::Slide,
            speed: Speed::Normal,
            quiet: false,
            schedule: false,
            from: "22:00".into(),
            to: "07:00".into(),
            urgent: true,
            muted: Vec::new(),
        }
    }
}

/// A time of the day as "HH:MM", in minutes since midnight.
pub fn minutes(hhmm: &str) -> Option<u16> {
    let (hours, minutes) = hhmm.split_once(':')?;
    let two_digits = |part: &str| (part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit())).then(|| part.parse::<u16>().ok()).flatten();
    let (hours, minutes) = (two_digits(hours)?, two_digits(minutes)?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// A way to show notifications, by its id: 2–32 lowercase letters, digits or dashes, starting with a letter.
fn is_format(id: &str) -> bool {
    (2..=32).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl NotificationSettings {
    /// Reads stored notification settings, keeping every valid field: each falls back on its own.
    pub fn parse(raw: &Value, fallback: &Self) -> Self {
        let text = |key: &str| raw.get(key).and_then(Value::as_str);
        let flag = |key: &str, fallback: bool| raw.get(key).and_then(Value::as_bool).unwrap_or(fallback);
        let whole = |key: &str, range: Range, fallback: u32| {
            raw.get(key)
                .and_then(Value::as_f64)
                .filter(|n| n.fract() == 0.0 && (f64::from(range.min)..=f64::from(range.max)).contains(n))
                .map_or(fallback, |n| n as u32)
        };
        let time = |key: &str, fallback: &str| text(key).filter(|t| minutes(t).is_some()).unwrap_or(fallback).to_owned();
        let muted = raw.get("muted").and_then(Value::as_array).and_then(|list| {
            let mut ids: Vec<String> = Vec::new();
            for id in list {
                let id = id.as_str()?;
                if !ids.iter().any(|known| known == id) {
                    ids.push(id.to_owned());
                }
            }
            Some(ids)
        });
        Self {
            format: text("format").filter(|id| is_format(id)).unwrap_or(&fallback.format).to_owned(),
            corner: Corner::ALL.into_iter().find(|c| text("corner") == Some(c.id())).unwrap_or(fallback.corner),
            side: Side::ALL.into_iter().find(|s| text("side") == Some(s.id())).unwrap_or(fallback.side),
            seconds: whole("seconds", SECONDS_RANGE, fallback.seconds),
            sticky: flag("sticky", fallback.sticky),
            bar: flag("bar", fallback.bar),
            max: whole("max", MAX_RANGE, fallback.max),
            actions: flag("actions", fallback.actions),
            large_text: flag("largeText", fallback.large_text),
            animation: Animation::ALL.into_iter().find(|a| text("animation") == Some(a.id())).unwrap_or(fallback.animation),
            speed: Speed::ALL.into_iter().find(|s| text("speed") == Some(s.id())).unwrap_or(fallback.speed),
            quiet: flag("quiet", fallback.quiet),
            schedule: flag("schedule", fallback.schedule),
            from: time("from", &fallback.from),
            to: time("to", &fallback.to),
            urgent: flag("urgent", fallback.urgent),
            muted: muted.unwrap_or_else(|| fallback.muted.clone()),
        }
    }

    /// How long a notification shows before it leaves on its own, in ms; `None` until closed.
    pub fn lifetime(&self) -> Option<u64> {
        (!self.sticky).then_some(u64::from(self.seconds) * 1000)
    }
}

/// Whether `minute` of the day falls in the daily quiet hours `from`–`to`, which may span midnight.
pub fn in_quiet_hours(settings: &NotificationSettings, minute: u16) -> bool {
    let (Some(from), Some(to)) = (minutes(&settings.from), minutes(&settings.to)) else { return false };
    if !settings.schedule || from == to {
        return false;
    }
    if from < to { minute >= from && minute < to } else { minute >= from || minute < to }
}

/// Do not disturb is on: by hand, or by the schedule.
pub fn is_quiet(settings: &NotificationSettings, minute: u16) -> bool {
    settings.quiet || in_quiet_hours(settings, minute)
}

/// What becomes of a notification: shown, only kept in the history, or dropped (its source is off).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    Show,
    History,
    Drop,
}

pub fn fate(source: &str, urgency: Urgency, settings: &NotificationSettings, minute: u16) -> Fate {
    if settings.muted.iter().any(|muted| muted == source) {
        return Fate::Drop;
    }
    if urgency == Urgency::Low {
        return Fate::History;
    }
    if is_quiet(settings, minute) && !(urgency == Urgency::Urgent && settings.urgent) {
        return Fate::History;
    }
    Fate::Show
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NOON: u16 = 12 * 60;

    fn at(hour: u16, minute: u16) -> u16 {
        hour * 60 + minute
    }

    #[test]
    fn keeps_every_valid_field_and_falls_back_field_by_field() {
        let defaults = NotificationSettings::default();
        let read = NotificationSettings::parse(
            &json!({ "format": "toast", "corner": "bottom-left", "seconds": 99, "bar": false, "from": "25:00", "muted": ["a", "a", "b"] }),
            &defaults,
        );
        let expected = NotificationSettings {
            format: "toast".into(),
            corner: Corner::BottomLeft,
            bar: false,
            muted: vec!["a".into(), "b".into()],
            ..defaults.clone()
        };
        assert_eq!(read, expected);
        assert_eq!(NotificationSettings::parse(&json!("nope"), &defaults), defaults);
        assert_eq!(NotificationSettings::parse(&json!({ "format": "My Notifier" }), &defaults).format, defaults.format);
        // A notifier from a plugin file keeps its place in the settings.
        assert_eq!(NotificationSettings::parse(&json!({ "format": "ticker" }), &defaults).format, "ticker");
        assert_eq!(NotificationSettings::parse(&json!({ "seconds": 7.5, "max": 5.0, "muted": ["a", 3] }), &defaults).max, 5);
        assert_eq!(NotificationSettings::parse(&json!({ "seconds": 7.5, "muted": ["a", 3] }), &defaults), NotificationSettings::default());
    }

    #[test]
    fn saves_what_it_reads() {
        let settings = NotificationSettings {
            format: "pill".into(),
            corner: Corner::BottomRight,
            side: Side::Left,
            seconds: 9,
            large_text: true,
            animation: Animation::None,
            speed: Speed::Slow,
            muted: vec!["timer".into()],
            ..NotificationSettings::default()
        };
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!((&saved["corner"], &saved["largeText"], &saved["animation"]), (&json!("bottom-right"), &json!(true), &json!("none")));
        assert_eq!(NotificationSettings::parse(&saved, &NotificationSettings::default()), settings);
    }

    #[test]
    fn reads_a_time_of_the_day() {
        assert_eq!([minutes("00:00"), minutes("07:05"), minutes("23:59")], [Some(0), Some(425), Some(1439)]);
        for bad in ["24:00", "7:00", "07:60", "0700", "07:0", "aa:bb", "+7:00", ""] {
            assert_eq!(minutes(bad), None, "{bad}");
        }
    }

    #[test]
    fn do_not_disturb_follows_daily_hours_across_midnight_too() {
        let night = NotificationSettings { schedule: true, ..NotificationSettings::default() };
        assert!(in_quiet_hours(&night, at(23, 30)));
        assert!(in_quiet_hours(&night, at(6, 59)));
        assert!(!in_quiet_hours(&night, at(7, 0)));
        let lunch = NotificationSettings { from: "13:00".into(), to: "14:00".into(), ..night.clone() };
        assert!(in_quiet_hours(&lunch, at(13, 15)) && !in_quiet_hours(&lunch, at(14, 0)));
        assert!(!in_quiet_hours(&NotificationSettings { schedule: false, ..night.clone() }, at(23, 30)));
        assert!(!in_quiet_hours(&NotificationSettings { to: "22:00".into(), ..night }, at(23, 30)), "no hours at all");
    }

    #[test]
    fn keeps_notifications_in_the_history_but_lets_urgent_ones_through_when_allowed() {
        let quiet = NotificationSettings { quiet: true, ..NotificationSettings::default() };
        assert_eq!(fate("mail", Urgency::Normal, &quiet, NOON), Fate::History);
        assert_eq!(fate("mail", Urgency::Urgent, &quiet, NOON), Fate::Show);
        assert_eq!(fate("mail", Urgency::Urgent, &NotificationSettings { urgent: false, ..quiet }, NOON), Fate::History);
        assert_eq!(fate("mail", Urgency::Low, &NotificationSettings::default(), NOON), Fate::History);
        let muted = NotificationSettings { muted: vec!["mail".into()], ..NotificationSettings::default() };
        assert_eq!(fate("mail", Urgency::Urgent, &muted, NOON), Fate::Drop);
        assert_eq!(fate("chat", Urgency::Normal, &muted, NOON), Fate::Show);
    }

    #[test]
    fn a_notification_shows_for_the_chosen_time_or_until_closed() {
        assert_eq!(NotificationSettings::default().lifetime(), Some(5000));
        assert_eq!(NotificationSettings { sticky: true, ..NotificationSettings::default() }.lifetime(), None);
    }
}
