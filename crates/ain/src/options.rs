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
    Color(&'static str),
    /// A folder on disk; "" means the widget's default location.
    Folder {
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
}

impl Field {
    pub const fn new(key: &'static str, label: &'static str, kind: Kind) -> Self {
        Self { key, label, hint: "", kind, in_panel: false }
    }

    pub const fn hint(mut self, hint: &'static str) -> Self {
        self.hint = hint;
        self
    }

    pub const fn in_panel(mut self) -> Self {
        self.in_panel = true;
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
        }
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
    fn says_what_is_wrong_with_a_typed_number() {
        assert_eq!(number_problem(MINUTES, 25.0), None);
        assert_eq!(number_problem(MINUTES, 0.0).as_deref(), Some("Between 1 and 180 min."));
        assert_eq!(number_problem(MINUTES, 2.5).as_deref(), Some("In steps of 1 min."));
        assert_eq!(number_problem(MINUTES, f64::NAN).as_deref(), Some("Type a number."));
    }
}
