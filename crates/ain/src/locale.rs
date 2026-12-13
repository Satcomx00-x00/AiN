//! How dates and times read on this system: the language of day and month names, the order of
//! day and month, and a 12- or 24-hour clock. Every date or time the app shows goes through here.

use std::sync::OnceLock;

use jiff::{Timestamp, Zoned, tz::TimeZone};

/// The languages dates are written in; any other reads as English.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    English,
    French,
    German,
    Spanish,
    Italian,
    Portuguese,
    Dutch,
}

/// Day and month names, Monday and January first.
struct Names {
    days: [&'static str; 7],
    short_days: [&'static str; 7],
    months: [&'static str; 12],
}

const ENGLISH: Names = Names {
    days: ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
    short_days: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    months: ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
};
const FRENCH: Names = Names {
    days: ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"],
    short_days: ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."],
    months: ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
};
const GERMAN: Names = Names {
    days: ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"],
    short_days: ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."],
    months: ["January", "February", "März", "April", "Mai", "June", "July", "August", "September", "October", "November", "December"],
};
const SPANISH: Names = Names {
    days: ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"],
    short_days: ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"],
    months: ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
};
const ITALIAN: Names = Names {
    days: ["lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato", "domenica"],
    short_days: ["lun", "mar", "mer", "gio", "ven", "sab", "dom"],
    months: [
        "gennaio",
        "febbraio",
        "marzo",
        "aprile",
        "maggio",
        "giugno",
        "luglio",
        "agosto",
        "settembre",
        "ottobre",
        "novembre",
        "dicembre",
    ],
};
const PORTUGUESE: Names = Names {
    days: ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"],
    short_days: ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."],
    months: ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"],
};
const DUTCH: Names = Names {
    days: ["maandag", "dinsdag", "woensdag", "donderdag", "vrijdag", "zaterdag", "zondag"],
    short_days: ["ma", "di", "wo", "do", "vr", "za", "zo"],
    months: ["januari", "februari", "maart", "april", "mei", "june", "july", "augustus", "september", "october", "november", "december"],
};

/// Countries that read the time on a 12-hour clock.
const TWELVE_HOUR: [&str; 12] = ["US", "CA", "AU", "NZ", "IN", "PH", "PK", "EG", "SA", "CO", "BD", "MY"];
/// English-speaking countries that write the day before the month.
const DAY_FIRST_ENGLISH: [&str; 6] = ["GB", "IE", "AU", "NZ", "IN", "ZA"];

/// How dates and times are written somewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Locale {
    language: Language,
    /// "December 10" rather than "10 December".
    month_first: bool,
    /// A 12-hour clock with AM and PM.
    twelve: bool,
}

impl Locale {
    /// The conventions of a locale named as systems name them: "fr-FR", "en_US.UTF-8", "de".
    pub fn of(tag: &str) -> Self {
        let tag = tag.split(['.', '@']).next().unwrap_or_default();
        let mut parts = tag.split(['-', '_']);
        let language = match parts.next().unwrap_or_default().to_ascii_lowercase().as_str() {
            "fr" => Language::French,
            "de" => Language::German,
            "es" => Language::Spanish,
            "it" => Language::Italian,
            "pt" => Language::Portuguese,
            "nl" => Language::Dutch,
            _ => Language::English,
        };
        // The country is the two-letter part: a script ("zh-Hans-CN") may come before it.
        let country = parts.find(|part| part.len() == 2).map(str::to_ascii_uppercase);
        let country = country.as_deref();
        Self {
            language,
            month_first: language == Language::English && !country.is_some_and(|country| DAY_FIRST_ENGLISH.contains(&country)),
            // French Canada keeps the 24-hour clock.
            twelve: language != Language::French && country.is_some_and(|country| TWELVE_HOUR.contains(&country)),
        }
    }

    /// The same conventions with the clock the user set, where the system has a setting for it.
    pub fn with_clock(self, twelve: Option<bool>) -> Self {
        Self { twelve: twelve.unwrap_or(self.twelve), ..self }
    }

    /// This system's conventions, read once.
    pub fn system() -> Self {
        static SYSTEM: OnceLock<Locale> = OnceLock::new();
        *SYSTEM.get_or_init(|| Self::of(&os::name().unwrap_or_default()).with_clock(os::twelve_hour()))
    }

    fn names(&self) -> &'static Names {
        match self.language {
            Language::English => &ENGLISH,
            Language::French => &FRENCH,
            Language::German => &GERMAN,
            Language::Spanish => &SPANISH,
            Language::Italian => &ITALIAN,
            Language::Portuguese => &PORTUGUESE,
            Language::Dutch => &DUTCH,
        }
    }

    /// Whether a clock set to `format` shows 12 hours: "12" and "24" say so, anything else ("auto") follows the system.
    fn twelve(&self, format: &str) -> bool {
        match format {
            "12" => true,
            "24" => false,
            _ => self.twelve,
        }
    }

    /// Hours and minutes: "15:04", or "03:04 PM" on a 12-hour clock.
    pub fn time(&self, time: &Zoned, format: &str) -> String {
        if self.twelve(format) { time.strftime("%I:%M %p").to_string() } else { time.strftime("%H:%M").to_string() }
    }

    /// Hours, minutes and seconds, on the system's clock.
    pub fn time_with_seconds(&self, time: &Zoned) -> String {
        if self.twelve { time.strftime("%I:%M:%S %p").to_string() } else { time.strftime("%H:%M:%S").to_string() }
    }

    /// The day in full, without the year: "Thursday, December 10", "jeudi 10 décembre".
    pub fn long_date(&self, time: &Zoned) -> String {
        let names = self.names();
        let weekday = names.days[usize::from(time.weekday().to_monday_zero_offset().unsigned_abs())];
        let month = names.months[usize::from(time.month().unsigned_abs()).saturating_sub(1) % 12];
        let day = time.day();
        match self.language {
            Language::English if self.month_first => format!("{weekday}, {month} {day}"),
            Language::German => format!("{weekday}, {day}. {month}"),
            Language::Spanish | Language::Portuguese => format!("{weekday}, {day} de {month}"),
            _ => format!("{weekday} {day} {month}"),
        }
    }

    /// The month and the year over a calendar: "December 2026", "décembre 2026".
    pub fn month_year(&self, time: &Zoned) -> String {
        let month = self.names().months[usize::from(time.month().unsigned_abs()).saturating_sub(1) % 12];
        let year = time.year();
        match self.language {
            Language::German => format!("{month} {year}"),
            Language::Spanish | Language::Portuguese => format!("{month} de {year}"),
            _ => format!("{month} {year}"),
        }
    }

    /// Whether a week starts on Monday here: everywhere but where English writes the month first
    /// (the United States), which starts it on Sunday.
    pub fn weeks_start_on_monday(&self) -> bool {
        !(self.language == Language::English && self.month_first)
    }

    /// The first letter of each day over a calendar, from the day a week starts on: "L M M J V S D".
    pub fn day_initials(&self) -> [String; 7] {
        let names = self.names();
        let initial = |at: usize| names.days[at].chars().next().map(|first| first.to_uppercase().collect()).unwrap_or_default();
        if self.weeks_start_on_monday() { std::array::from_fn(initial) } else { std::array::from_fn(|at| initial((at + 6) % 7)) }
    }

    /// The day in short, for the pill: "Thu 10", "jeu. 10".
    pub fn short_date(&self, time: &Zoned) -> String {
        let weekday = self.names().short_days[usize::from(time.weekday().to_monday_zero_offset().unsigned_abs())];
        let day = time.day();
        match self.language {
            Language::German => format!("{weekday}, {day}."),
            Language::Portuguese => format!("{weekday}, {day}"),
            _ => format!("{weekday} {day}"),
        }
    }
}

/// Unix milliseconds as a time in the system's time zone.
pub fn local(at: u64) -> Zoned {
    let time = i64::try_from(at).ok().and_then(|at| Timestamp::from_millisecond(at).ok());
    time.unwrap_or(Timestamp::UNIX_EPOCH).to_zoned(TimeZone::system())
}

/// The hours and minutes of a moment (Unix milliseconds), as this system writes them.
pub fn time_of(at: u64) -> String {
    Locale::system().time(&local(at), "auto")
}

#[cfg(windows)]
mod os {
    use windows::Win32::Globalization::{GetLocaleInfoEx, GetUserDefaultLocaleName, LOCALE_ITIME};

    /// LOCALE_NAME_MAX_LENGTH.
    const NAME: usize = 85;

    fn text(buffer: &[u16], written: i32) -> Option<String> {
        let length = usize::try_from(written).ok()?.checked_sub(1)?;
        Some(String::from_utf16_lossy(buffer.get(..length)?))
    }

    /// The user's locale, as Windows names it: "fr-FR".
    pub fn name() -> Option<String> {
        let mut buffer = [0u16; NAME];
        // SAFETY: the call writes at most the buffer's length, and says how much it wrote.
        let written = unsafe { GetUserDefaultLocaleName(&mut buffer) };
        text(&buffer, written)
    }

    /// The clock chosen in the regional settings: "0" is the 12-hour one.
    pub fn twelve_hour() -> Option<bool> {
        let mut buffer = [0u16; 4];
        // SAFETY: a null name is the user's default locale; the call writes at most the buffer's length.
        let written = unsafe { GetLocaleInfoEx(windows::core::PCWSTR::null(), LOCALE_ITIME, Some(&mut buffer)) };
        text(&buffer, written).map(|clock| clock == "0")
    }
}

#[cfg(not(windows))]
mod os {
    /// The locale times are written in, as the environment names it: "fr_FR.UTF-8".
    pub fn name() -> Option<String> {
        ["LC_ALL", "LC_TIME", "LANG"].into_iter().find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()))
    }

    /// The clock chosen in GNOME's settings, where there are any.
    pub fn twelve_hour() -> Option<bool> {
        if !ain_core::platform::on_path("gsettings") {
            return None;
        }
        let asked = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "clock-format"]).output().ok()?;
        let clock = String::from_utf8_lossy(&asked.stdout);
        match clock.trim().trim_matches('\'') {
            "12h" => Some(true),
            "24h" => Some(false),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Zoned {
        text.parse().unwrap()
    }

    #[test]
    fn reads_a_locale_as_any_system_names_it() {
        let french = Locale { language: Language::French, month_first: false, twelve: false };
        for tag in ["fr-FR", "fr_FR.UTF-8", "fr", "FR_be@euro", "fr-CA"] {
            assert_eq!(Locale::of(tag), french, "{tag}");
        }
        assert_eq!(Locale::of("en-US"), Locale { language: Language::English, month_first: true, twelve: true });
        assert_eq!(Locale::of("en_GB.UTF-8"), Locale { language: Language::English, month_first: false, twelve: false });
        // Unknown languages and no locale at all read as English, on a 24-hour clock.
        for tag in ["", "C", "POSIX", "ja-JP", "zh-Hans-CN"] {
            assert_eq!(Locale::of(tag), Locale { language: Language::English, month_first: true, twelve: false }, "{tag}");
        }
    }

    #[test]
    fn writes_the_month_and_starts_the_week_where_the_locale_does() {
        let december = at("2026-12-13T12:00:00[UTC]");
        assert_eq!(Locale::of("fr-FR").month_year(&december), "décembre 2026");
        assert_eq!(Locale::of("en-US").month_year(&december), "December 2026");
        assert_eq!(Locale::of("es-ES").month_year(&december), "diciembre de 2026");
        assert_eq!(Locale::of("fr-FR").day_initials(), ["L", "M", "M", "J", "V", "S", "D"]);
        assert_eq!(Locale::of("en-US").day_initials(), ["S", "M", "T", "W", "T", "F", "S"]);
        assert!(Locale::of("fr-FR").weeks_start_on_monday() && Locale::of("en-GB").weeks_start_on_monday());
        assert!(!Locale::of("en-US").weeks_start_on_monday());
    }

    #[test]
    fn auto_follows_the_locales_clock_and_a_chosen_format_wins() {
        let afternoon = at("2026-12-09T15:04:05[UTC]");
        let (american, french) = (Locale::of("en-US"), Locale::of("fr-FR"));
        assert_eq!(american.time(&afternoon, "auto"), "03:04 PM");
        assert_eq!(french.time(&afternoon, "auto"), "15:04");
        assert_eq!(american.time(&afternoon, "24"), "15:04");
        assert_eq!(french.time(&afternoon, "12"), "03:04 PM");
        assert_eq!(french.time(&at("2026-12-09T00:30:00[UTC]"), "12"), "12:30 AM");
        assert_eq!(american.time_with_seconds(&afternoon), "03:04:05 PM");
        assert_eq!(french.time_with_seconds(&afternoon), "15:04:05");
    }

    #[test]
    fn the_systems_own_clock_setting_wins_over_the_locales_habit() {
        let afternoon = at("2026-12-09T15:04:05[UTC]");
        assert_eq!(Locale::of("en-US").with_clock(Some(false)).time(&afternoon, "auto"), "15:04");
        assert_eq!(Locale::of("fr-FR").with_clock(Some(true)).time(&afternoon, "auto"), "03:04 PM");
        assert_eq!(Locale::of("fr-FR").with_clock(None).time(&afternoon, "auto"), "15:04");
    }

    #[test]
    fn writes_the_day_in_the_locales_language_and_order() {
        let thursday = at("2026-12-10T12:00:00[UTC]");
        let long = |tag: &str| Locale::of(tag).long_date(&thursday);
        assert_eq!(long("en-US"), "Thursday, December 10");
        assert_eq!(long("en-GB"), "Thursday 10 December");
        assert_eq!(long("fr-FR"), "jeudi 10 décembre");
        assert_eq!(long("de-DE"), "Donnerstag, 10. December");
        assert_eq!(long("es-ES"), "jueves, 10 de diciembre");
        assert_eq!(long("it-IT"), "giovedì 10 dicembre");
        assert_eq!(long("pt-BR"), "quinta-feira, 10 de dezembro");
        assert_eq!(long("nl-NL"), "donderdag 10 december");
    }

    #[test]
    fn writes_the_day_in_short_for_the_pill() {
        let sunday = at("2027-01-03T12:00:00[UTC]");
        let short = |tag: &str| Locale::of(tag).short_date(&sunday);
        assert_eq!(short("en-US"), "Sun 3");
        assert_eq!(short("fr-FR"), "dim. 3");
        assert_eq!(short("de-DE"), "So., 3.");
        assert_eq!(short("pt-PT"), "dom., 3");
    }

    #[test]
    fn a_moment_out_of_range_is_the_epoch() {
        assert_eq!(local(u64::MAX).timestamp(), Timestamp::UNIX_EPOCH);
    }
}
