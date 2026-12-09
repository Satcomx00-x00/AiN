//! Commands on global shortcuts: the island as a multi-tool. For example clipboard history on
//! Win+Shift+B, pasting the chosen item into the app you were in.
//!
//! The app registers the shortcuts and shows the popup or the capture overlay for whichever
//! fires; this module says what a command is, tells the features when an "action" command's key
//! goes down or up, and does the paste (`windows.rs`, `macos.rs`, `linux.rs`).

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
use windows as os;

/// Elsewhere, the item is only copied.
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod os {
    pub fn foreground() -> Option<isize> {
        None
    }
    pub fn paste_into(_previous: Option<isize>) {}
}

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::Event;

/// Where a command shows up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    /// The small launcher-style popup.
    Popup,
    /// A capture of the screen under the pointer, shown full-screen.
    Screen,
    /// No window: the feature that owns the command acts on it, and hears the key's release too
    /// (for "hold to talk").
    Action,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    Press,
    Release,
    /// Run from the settings window rather than the keyboard: there will be no release.
    Tap,
}

/// Broadcast when an "action" command's shortcut is pressed or released.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub command: String,
    pub kind: ActionKind,
}
impl Event for Action {}

/// Explains a shortcut's registration failure in user terms.
pub fn reason(error: &str) -> String {
    if error.contains("AlreadyRegistered") || error.contains("already registered") || error.contains("FailedToRegister") {
        "Already used by the system or another app".into()
    } else if error.contains("parse") || error.contains("Unrecognized") || error.contains("invalid") {
        "Not a valid shortcut".into()
    } else {
        error.into()
    }
}

/// The window (on macOS, the app) that had focus before the popup or the overlay took it, to
/// paste into afterwards.
#[derive(Default)]
pub struct Previous(Mutex<Option<isize>>);

impl Previous {
    /// Remembers who has focus now; call it just before showing the popup.
    pub fn remember(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = os::foreground();
    }

    /// Gives focus back and pastes (Ctrl+V; Cmd+V on macOS) into it. It waits briefly for focus
    /// to settle: call it off the main thread, once the popup is hidden.
    pub fn paste(&self) {
        let previous = self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        os::paste_into(previous);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_failures_in_user_terms() {
        assert_eq!(reason("AlreadyRegistered(HotKey { .. })"), "Already used by the system or another app");
        assert_eq!(reason("FailedToRegister(\"Super+B\")"), "Already used by the system or another app");
        assert_eq!(reason("Unrecognized hotkey key"), "Not a valid shortcut");
    }
}
