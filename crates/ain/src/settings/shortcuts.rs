//! Settings → Shortcuts: the keys that run each widget's commands from anywhere. Click Change,
//! then press the new keys.

use ain_core::popup::ActionKind;
use gpui_kit::{
    App, Context, Div, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, Modifiers, ParentElement, Render, SharedString, Styled,
    Subscription, Window,
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        kbd::Kbd,
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};

use super::controls::{caption, group, note, page, sought};
use crate::{
    app::{self, Ain},
    shortcuts::{self, Entry, entries, keycaps, shortcut_of},
    widget::{Command, Meta},
};

/// The key a press names, as the DOM's `KeyboardEvent.code` does ("KeyB", "Digit4", "F9",
/// "ArrowUp"): what stored shortcuts are written with. `None` for a key shortcuts can't use.
pub fn code_of(key: &str) -> Option<String> {
    let mut letters = key.chars();
    if let (Some(only), None) = (letters.next(), letters.next()) {
        return match only {
            'a'..='z' | 'A'..='Z' => Some(format!("Key{}", only.to_ascii_uppercase())),
            '0'..='9' => Some(format!("Digit{only}")),
            _ => symbol(only).map(str::to_string),
        };
    }
    let named = match key {
        "space" => "Space",
        "enter" => "Enter",
        "tab" => "Tab",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "insert" => "Insert",
        _ => {
            let number = key.strip_prefix('f')?.parse::<u8>().ok()?;
            return (1..=24).contains(&number).then(|| format!("F{number}"));
        }
    };
    Some(named.to_string())
}

/// A punctuation key by what it types, with or without Shift (as a US keyboard lays them out).
fn symbol(typed: char) -> Option<&'static str> {
    Some(match typed {
        ' ' => "Space",
        '`' | '~' => "Backquote",
        '-' | '_' => "Minus",
        '=' | '+' => "Equal",
        '[' | '{' => "BracketLeft",
        ']' | '}' => "BracketRight",
        '\\' | '|' => "Backslash",
        ';' | ':' => "Semicolon",
        '\'' | '"' => "Quote",
        ',' | '<' => "Comma",
        '.' | '>' => "Period",
        '/' | '?' => "Slash",
        '!' => "Digit1",
        '@' => "Digit2",
        '#' => "Digit3",
        '$' => "Digit4",
        '%' => "Digit5",
        '^' => "Digit6",
        '&' => "Digit7",
        '*' => "Digit8",
        '(' => "Digit9",
        ')' => "Digit0",
        _ => return None,
    })
}

/// A shortcut from a key press, as it is stored ("Super+Shift+KeyB"): the modifiers held, in the
/// order Ctrl, Alt, Shift, Super, then the key. `None` for a key that can't be one, or pressed
/// with no modifier (function keys excepted: they work alone).
pub fn from_key(modifiers: Modifiers, key: &str) -> Option<String> {
    let code = code_of(key)?;
    let held = [(modifiers.control, "Ctrl"), (modifiers.alt, "Alt"), (modifiers.shift, "Shift"), (modifiers.platform, "Super")];
    let mut parts: Vec<&str> = held.iter().filter(|(down, _)| *down).map(|(_, name)| *name).collect();
    let function_key = code.strip_prefix('F').is_some_and(|number| number.parse::<u8>().is_ok());
    if parts.is_empty() && !function_key {
        return None;
    }
    parts.push(&code);
    Some(parts.join("+"))
}

/// What a key press means while a shortcut is being recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    /// Escape: keep the shortcut as it was.
    Cancel,
    /// Backspace or Delete: no shortcut.
    Off,
    Keys(String),
}

/// Reads a key press while recording; `None` when it settles nothing yet.
pub fn recorded(modifiers: Modifiers, key: &str) -> Option<Recorded> {
    match key {
        "escape" => Some(Recorded::Cancel),
        "backspace" | "delete" => Some(Recorded::Off),
        _ => from_key(modifiers, key).map(Recorded::Keys),
    }
}

/// A command's row on the Shortcuts page, by what it's called: "Dictate · Dictation".
pub fn title(command: &Command, widget: &Meta) -> String {
    format!("{} · {}", command.label, widget.label)
}

pub struct Shortcuts {
    /// The widget whose commands these are, at the top of its page; `None` for the page of them all.
    only: Option<&'static str>,
    /// The command whose next key press becomes its shortcut.
    recording: Option<String>,
    /// Holds the keyboard while recording.
    focus: FocusHandle,
    _settings: Subscription,
    _failures: Subscription,
}

impl Shortcuts {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            only: None,
            recording: None,
            focus: cx.focus_handle(),
            _settings: cx.observe_global::<Ain>(|_, cx| cx.notify()),
            _failures: cx.observe_global::<shortcuts::Shortcuts>(|_, cx| cx.notify()),
        }
    }

    /// One widget's shortcuts, as the top of its page shows them.
    pub fn of(widget: &'static str, cx: &mut Context<Self>) -> Self {
        Self { only: Some(widget), ..Self::new(cx) }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = self.recording.clone() else { return };
        cx.stop_propagation();
        let Some(recorded) = recorded(event.keystroke.modifiers, &event.keystroke.key) else { return };
        self.recording = None;
        match recorded {
            Recorded::Cancel => {}
            Recorded::Off => app::save(cx, |settings| _ = settings.shortcuts.insert(command, None)),
            Recorded::Keys(keys) => app::save(cx, |settings| _ = settings.shortcuts.insert(command, Some(keys))),
        }
        cx.notify();
    }

    /// Why the system refused a command's shortcut, if it did.
    fn failure(id: &str, cx: &App) -> Option<String> {
        cx.try_global::<shortcuts::Shortcuts>().and_then(|shortcuts| shortcuts.failures.get(id).cloned())
    }

    /// A shortcut's recorder: the keys, Change (then press the new ones), Reset when changed, and Try it.
    fn recorder(&self, entry: Entry, cx: &mut Context<Self>) -> Div {
        let id = entry.id();
        let settings = &cx.global::<Ain>().settings;
        let current = shortcut_of(&entry, &settings.shortcuts);
        let is_default = !settings.shortcuts.contains_key(&id);
        let recording = self.recording.as_deref() == Some(id.as_str());
        let muted = cx.theme().muted_foreground;

        let keys = if recording {
            div().text_xs().text_color(muted).child("Esc to cancel, Backspace to turn off").into_any_element()
        } else if let Some(shortcut) = &current {
            h_flex().gap_1().children(keycaps(shortcut).into_iter().map(Kbd::label)).into_any_element()
        } else {
            div().text_sm().text_color(muted).child("Off").into_any_element()
        };
        let button = |name: &str, label: &'static str| Button::new(SharedString::from(format!("{name}-{id}"))).label(label).small();
        let change = {
            let id = id.clone();
            let button = button("change", if recording { "Press keys…" } else { "Change" });
            let button = if recording { button.primary() } else { button };
            button.on_click(cx.listener(move |shortcuts, _, window, cx| {
                // A second click gives up.
                shortcuts.recording = (shortcuts.recording.as_deref() != Some(id.as_str())).then(|| id.clone());
                shortcuts.focus.focus(window, cx);
                cx.notify();
            }))
        };
        let reset = (!is_default).then(|| {
            let id = id.clone();
            button("reset", "Reset").on_click(move |_, _, cx| app::save(cx, |settings| _ = settings.shortcuts.remove(&id)))
        });
        let try_it = {
            let (id, surface) = (id.clone(), entry.command.surface);
            button("try", "Try it").ghost().on_click(move |_, _, cx| shortcuts::trigger(cx, &id, surface, ActionKind::Tap))
        };
        h_flex().flex_none().items_center().gap_2().child(keys).child(change).children(reset).child(try_it)
    }

    fn row(&self, entry: Entry, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let failed = Self::failure(&entry.id(), cx);
        let danger = cx.theme().danger;
        let hint = match &failed {
            Some(why) => format!("{} — {why}: pick another shortcut.", entry.command.description),
            None => entry.command.description.to_string(),
        };
        let title = title(entry.command, entry.widget);
        let row = h_flex()
            .items_center()
            .justify_between()
            .gap_4()
            .px_4()
            .py_3()
            .child(caption(title.clone(), hint, cx).when(failed.is_some(), |caption| caption.text_color(danger)))
            .child(self.recorder(entry, cx));
        sought(row, &title, cx).into_any_element()
    }

    /// A widget's shortcut at the top of its page: named only when the widget has several, and
    /// saying so when the system couldn't take it.
    fn compact(&self, entry: Entry, named: bool, cx: &mut Context<Self>) -> Div {
        let failed = Self::failure(&entry.id(), cx);
        let (muted, danger) = (cx.theme().muted_foreground, cx.theme().danger);
        let label = page_label(entry.command.label, named, failed.is_some());
        let why = failed.map_or_else(|| entry.command.description.to_string(), |why| format!("{why}: pick another shortcut."));
        let failed = label.ends_with(NOT_SET);
        h_flex()
            .items_center()
            .justify_between()
            .gap_4()
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(if failed { danger } else { muted })
                            .child(label),
                    )
                    .child(div().text_xs().text_color(muted).child(why)),
            )
            .child(self.recorder(entry, cx))
    }
}

const NOT_SET: &str = " — not set";

/// What a widget's page calls one of its shortcuts.
pub fn page_label(command: &str, named: bool, failed: bool) -> String {
    format!("{}{}", if named { command } else { "Shortcut" }, if failed { NOT_SET } else { "" })
}

/// The commands of `widget`, or of every widget.
pub fn commands_of(widget: Option<&str>) -> Vec<Entry> {
    entries().into_iter().filter(|entry| widget.is_none_or(|id| entry.widget.id == id)).collect()
}

impl Render for Shortcuts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = commands_of(self.only);
        if self.only.is_some() {
            let named = entries.len() > 1;
            let rows: Vec<_> = entries.into_iter().map(|entry| self.compact(entry, named, cx)).collect();
            return v_flex().gap_2().track_focus(&self.focus).on_key_down(cx.listener(Self::key_down)).children(rows);
        }
        let rows: Vec<_> = entries.into_iter().map(|entry| self.row(entry, cx)).collect();
        let lead = "Keys that work anywhere, even while another app has the focus. Click Change, then press the new keys.";
        page("Shortcuts", lead, cx)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(if rows.is_empty() { note("No shortcuts.", cx) } else { group(None, rows, cx) })
            .child(note("Win + a single letter is reserved by Windows: add Shift or Alt.", cx))
    }
}

#[cfg(test)]
mod tests {
    use global_hotkey::hotkey::HotKey;

    use super::*;

    fn held(control: bool, alt: bool, shift: bool, platform: bool) -> Modifiers {
        Modifiers { control, alt, shift, platform, function: false }
    }

    #[test]
    fn builds_a_shortcut_from_a_key_press() {
        assert_eq!(from_key(held(false, false, true, true), "b").as_deref(), Some("Shift+Super+KeyB"));
        assert_eq!(from_key(held(true, true, false, false), "4").as_deref(), Some("Ctrl+Alt+Digit4"));
        assert_eq!(from_key(held(true, true, true, true), "up").as_deref(), Some("Ctrl+Alt+Shift+Super+ArrowUp"));
        assert_eq!(from_key(held(true, false, false, false), "`").as_deref(), Some("Ctrl+Backquote"));
        assert_eq!(from_key(held(false, true, false, false), "space").as_deref(), Some("Alt+Space"));
        // Shift changes what a key types, not which key it is.
        assert_eq!(from_key(held(true, false, true, false), "$").as_deref(), Some("Ctrl+Shift+Digit4"));
        assert_eq!(from_key(held(false, false, true, true), "B").as_deref(), Some("Shift+Super+KeyB"));
    }

    #[test]
    fn a_plain_key_is_no_shortcut_unless_it_is_a_function_key() {
        assert_eq!(from_key(Modifiers::default(), "b"), None);
        assert_eq!(from_key(Modifiers::default(), "space"), None);
        assert_eq!(from_key(Modifiers::default(), "f9").as_deref(), Some("F9"));
        assert_eq!(from_key(held(false, false, true, false), "f12").as_deref(), Some("Shift+F12"));
        assert_eq!(from_key(held(true, false, false, false), "f"), Some("Ctrl+KeyF".into()));
    }

    #[test]
    fn keys_shortcuts_cannot_use_are_ignored() {
        for key in ["", "shift", "control", "capslock", "f0", "f25", "fn", "é", "unknown"] {
            assert_eq!(from_key(held(true, false, false, false), key), None, "{key}");
        }
    }

    #[test]
    fn escape_cancels_and_backspace_turns_off() {
        let ctrl = held(true, false, false, false);
        assert_eq!(recorded(Modifiers::default(), "escape"), Some(Recorded::Cancel));
        assert_eq!(recorded(ctrl, "backspace"), Some(Recorded::Off));
        assert_eq!(recorded(Modifiers::default(), "delete"), Some(Recorded::Off));
        assert_eq!(recorded(ctrl, "k"), Some(Recorded::Keys("Ctrl+KeyK".into())));
        assert_eq!(recorded(Modifiers::default(), "k"), None, "nothing settled yet");
    }

    #[test]
    fn every_recorded_shortcut_is_one_the_system_understands() {
        let named = ["space", "enter", "tab", "up", "down", "left", "right", "home", "end", "pageup", "pagedown", "insert", "f1", "f24"];
        let typed = "abcxyz0189`-=[]\\;',./~_+{}|:\"<>?!@#$%^&*()";
        let keys = named.iter().map(|key| key.to_string()).chain(typed.chars().map(String::from));
        for key in keys {
            let shortcut = from_key(held(true, false, true, false), &key).unwrap_or_else(|| panic!("{key} gives no shortcut"));
            assert!(shortcut.parse::<HotKey>().is_ok(), "{key} → {shortcut}");
        }
    }

    #[test]
    fn a_widgets_page_names_its_shortcut_only_among_several_and_says_when_it_is_not_set() {
        assert_eq!(page_label("Dictate", false, false), "Shortcut");
        assert_eq!(page_label("Dictate", true, false), "Dictate");
        assert_eq!(page_label("Dictate", false, true), "Shortcut — not set");
        assert_eq!(page_label("Dictate", true, true), "Dictate — not set");
    }

    #[test]
    fn a_widgets_page_shows_its_own_commands() {
        assert_eq!(commands_of(None).len(), entries().len());
        for entry in entries() {
            let own = commands_of(Some(entry.widget.id));
            assert!(!own.is_empty() && own.iter().all(|other| other.widget.id == entry.widget.id));
            assert_eq!(title(entry.command, entry.widget), format!("{} · {}", entry.command.label, entry.widget.label));
        }
        assert!(commands_of(Some("no-such-widget")).is_empty());
    }

    #[test]
    fn recorded_shortcuts_show_as_keycaps() {
        let shortcut = from_key(held(false, false, true, true), "b").unwrap();
        assert_eq!(keycaps(&shortcut), ["Shift", "Win", "B"]);
    }
}
