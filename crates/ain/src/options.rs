//! A widget's options: it declares its fields once; the settings window draws a control for each,
//! and the widget reads the saved values (or the defaults) from the settings.

use serde_json::Value;

use crate::theme::parse_hex;

/// What kind of value a field holds, with its default.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Toggle(bool),
    Number {
        default: f64,
        min: f64,
        max: f64,
        step: f64,
        unit: &'static str,
        /// Drawn as a box to type the number in rather than a slider: for wide ranges, e.g. a port.
        boxed: bool,
    },
    /// One of `(value, label)`; the default is one of the values.
    Choice {
        default: &'static str,
        choices: &'static [(&'static str, &'static str)],
    },
    /// Free text; "" for none.
    Text {
        default: &'static str,
        placeholder: &'static str,
        multiline: bool,
    },
    /// An API key or a token: typed hidden, kept in the system's credential store, never in the settings.
    Secret {
        placeholder: &'static str,
    },
    /// A color, as "#rrggbb".
    #[allow(dead_code, reason = "no built-in widget has a color option yet; Settings already draws one")]
    Color(&'static str),
    /// A folder on disk; "" means the widget's default location.
    Folder {
        placeholder: &'static str,
    },
    /// A list of short texts (app names…), stored as an array: each trimmed, none empty, none twice.
    List {
        placeholder: &'static str,
    },
}

/// One option of a widget.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Field {
    /// Its key under the widget's id in the settings' `options`.
    pub key: &'static str,
    pub label: &'static str,
    /// One line under the control; "" for none.
    pub hint: &'static str,
    pub kind: Kind,
    /// Drawn by the widget's own settings panel rather than as a standard control.
    pub in_panel: bool,
    /// Only matters on the collapsed pill: Settings → Pill offers it while the widget is placed there.
    pub pill: bool,
    /// Can't be left empty (a text, a secret): Settings says the widget needs setting up until it's filled in.
    pub required: bool,
}

impl Field {
    pub const fn new(key: &'static str, label: &'static str, kind: Kind) -> Self {
        Self { key, label, hint: "", kind, in_panel: false, pill: false, required: false }
    }

    pub const fn hint(mut self, hint: &'static str) -> Self {
        self.hint = hint;
        self
    }

    pub const fn in_panel(mut self) -> Self {
        self.in_panel = true;
        self
    }

    pub const fn pill(mut self) -> Self {
        self.pill = true;
        self
    }

    #[allow(dead_code, reason = "no built-in widget has a required option yet; Settings already asks for one")]
    pub const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// The stored value if it fits the field, otherwise the field's default.
    pub fn value(&self, stored: Option<&Value>) -> Value {
        match self.kind {
            Kind::Toggle(default) => stored.and_then(Value::as_bool).unwrap_or(default).into(),
            Kind::Number { default, min, max, .. } => {
                stored.and_then(Value::as_f64).filter(|n| n.is_finite()).map_or(default, |n| n.clamp(min, max)).into()
            }
            Kind::Choice { default, choices } => {
                stored.and_then(Value::as_str).filter(|value| choices.iter().any(|(choice, _)| choice == value)).unwrap_or(default).into()
            }
            Kind::Text { default, .. } => stored.and_then(Value::as_str).map_or(default, str::trim).into(),
            // Never in the settings.
            Kind::Secret { .. } => "".into(),
            Kind::Color(default) => stored
                .and_then(Value::as_str)
                .filter(|c| parse_hex(c).is_some())
                .map_or_else(|| default.to_string(), str::to_ascii_lowercase)
                .into(),
            Kind::Folder { .. } => stored.and_then(Value::as_str).map_or("", str::trim).into(),
            Kind::List { .. } => stored.filter(|stored| stored.is_array()).map_or_else(Vec::new, |stored| listed(Some(stored))).into(),
        }
    }
}

/// The labels of the required fields left empty: what a widget still needs before it can work.
/// `stored` gives a field's saved value by its key; `saved` tells which secrets are in the
/// credential store.
pub fn unset<'a>(fields: &[Field], stored: impl Fn(&str) -> Option<&'a Value>, saved: impl Fn(&str) -> bool) -> Vec<&'static str> {
    let empty = |field: &Field| match field.kind {
        Kind::Secret { .. } => !saved(field.key),
        Kind::Text { .. } => field.value(stored(field.key)).as_str().is_none_or(str::is_empty),
        _ => false,
    };
    fields.iter().filter(|field| field.required && empty(field)).map(|field| field.label).collect()
}

/// What a "Needs setup" mark says when pointed at: which options are still to fill in.
pub fn unset_hint(missing: &[&str]) -> String {
    format!("Still to fill in: {}", missing.join(", "))
}

/// `texts` as a list keeps them: each trimmed, without the empty ones and those already there.
fn tidy<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for text in texts.map(str::trim) {
        if !text.is_empty() && !list.iter().any(|known| known == text) {
            list.push(text.to_string());
        }
    }
    list
}

/// A list as typed in Settings, one text per line.
pub fn typed_list(typed: &str) -> Vec<String> {
    tidy(typed.lines())
}

/// A stored list, however it was saved: an array of texts, or one text holding them on lines or
/// between commas, as versions before the list kind saved it. Anything else is an empty list.
pub fn listed(stored: Option<&Value>) -> Vec<String> {
    match stored {
        Some(Value::Array(list)) => tidy(list.iter().filter_map(Value::as_str)),
        Some(Value::String(text)) => tidy(text.split(['\n', ','])),
        _ => Vec::new(),
    }
}

/// What's wrong with a typed number, or `None` when it fits the field.
pub fn number_problem(kind: Kind, value: f64) -> Option<String> {
    let Kind::Number { min, max, step, unit, .. } = kind else { return None };
    let unit = if unit.is_empty() { String::new() } else { format!(" {unit}") };
    if !value.is_finite() {
        return Some("Type a number.".into());
    }
    if value < min || value > max {
        return Some(format!("Between {min} and {max}{unit}."));
    }
    let steps = (value - min) / step;
    ((steps - steps.round()).abs() > 1e-9).then(|| format!("In steps of {step}{unit}."))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const MINUTES: Kind = Kind::Number { default: 5.0, min: 1.0, max: 180.0, step: 1.0, unit: "min", boxed: false };

    #[test]
    fn a_stored_value_is_kept_only_when_it_fits() {
        let toggle = Field::new("seconds", "Seconds", Kind::Toggle(true));
        assert_eq!(toggle.value(Some(&json!(false))), json!(false));
        assert_eq!(toggle.value(Some(&json!("no"))), json!(true));
        let number = Field::new("minutes", "Minutes", MINUTES);
        assert_eq!(number.value(Some(&json!(25))), json!(25.0));
        assert_eq!(number.value(Some(&json!(9000))), json!(180.0));
        assert_eq!(number.value(None), json!(5.0));
        let choice = Field::new("format", "Format", Kind::Choice { default: "auto", choices: &[("auto", "System"), ("24", "24-hour")] });
        assert_eq!(choice.value(Some(&json!("24"))), json!("24"));
        assert_eq!(choice.value(Some(&json!("36"))), json!("auto"));
        let color = Field::new("tint", "Tint", Kind::Color("#0a84ff"));
        assert_eq!(color.value(Some(&json!("#FFAA00"))), json!("#ffaa00"));
        assert_eq!(color.value(Some(&json!("orange"))), json!("#0a84ff"));
        assert_eq!(Field::new("key", "Key", Kind::Secret { placeholder: "" }).value(Some(&json!("leaked"))), json!(""));
    }

    #[test]
    fn lists_the_required_fields_left_empty_secrets_by_whether_one_is_saved() {
        let fields = [
            Field::new("city", "City", Kind::Text { default: "", placeholder: "", multiline: false }).required(),
            Field::new("token", "Token", Kind::Secret { placeholder: "" }).required(),
            Field::new("note", "Note", Kind::Text { default: "", placeholder: "", multiline: false }),
            Field::new("tint", "Tint", Kind::Color("#ff8800")),
        ];
        let (nothing, filled, blank) = (json!({}), json!({ "city": " Lyon " }), json!({ "city": "  " }));
        assert_eq!(unset(&fields, |key| nothing.get(key), |_| false), ["City", "Token"]);
        assert_eq!(unset(&fields, |key| filled.get(key), |key| key == "token"), [] as [&str; 0]);
        assert_eq!(unset(&fields, |key| blank.get(key), |_| true), ["City"], "spaces alone fill nothing in");
        assert_eq!(unset(&fields[2..], |key| nothing.get(key), |_| false), [] as [&str; 0], "nothing is required");
        assert_eq!(unset_hint(&["City", "Token"]), "Still to fill in: City, Token");
    }

    #[test]
    fn a_stored_list_is_kept_tidy_and_anything_else_is_an_empty_list() {
        let apps = Field::new("ignore", "Ignored apps", Kind::List { placeholder: "App name" });
        assert_eq!(apps.value(Some(&json!(["OBS", " Zoom ", "", 3, "OBS"]))), json!(["OBS", "Zoom"]));
        assert_eq!(apps.value(Some(&json!([]))), json!([]));
        assert_eq!(apps.value(Some(&json!("OBS\nZoom"))), json!([]), "a text is not a list");
        assert_eq!(apps.value(Some(&json!({ "0": "OBS" }))), json!([]));
        assert_eq!(apps.value(None), json!([]));
    }

    #[test]
    fn reads_a_typed_list_one_text_per_line() {
        assert_eq!(typed_list(" NVIDIA Broadcast \r\n\nOBS\nZoom, Inc.\nOBS\n"), ["NVIDIA Broadcast", "OBS", "Zoom, Inc."]);
        assert!(typed_list("  \n\n").is_empty());
    }

    #[test]
    fn reads_a_list_saved_as_an_array_or_as_the_text_it_used_to_be() {
        assert_eq!(listed(Some(&json!(["OBS", " Zoom ", "", 3, "OBS"]))), ["OBS", "Zoom"]);
        assert_eq!(listed(Some(&json!(" NVIDIA Broadcast \n\nOBS, Zoom\nOBS"))), ["NVIDIA Broadcast", "OBS", "Zoom"]);
        assert!(listed(None).is_empty() && listed(Some(&json!(true))).is_empty());
        // What Settings saves is what it shows again.
        let saved = Value::from(typed_list("OBS\nZoom"));
        assert_eq!(listed(Some(&saved)), ["OBS", "Zoom"]);
    }

    #[test]
    fn says_what_is_wrong_with_a_typed_number() {
        assert_eq!(number_problem(MINUTES, 25.0), None);
        assert_eq!(number_problem(MINUTES, 0.0).as_deref(), Some("Between 1 and 180 min."));
        assert_eq!(number_problem(MINUTES, 2.5).as_deref(), Some("In steps of 1 min."));
        assert_eq!(number_problem(MINUTES, f64::NAN).as_deref(), Some("Type a number."));
    }
}
