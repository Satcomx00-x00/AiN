//! Commands on global shortcuts: the island as a multi-tool. For example clipboard history on
//! Win+Shift+B, pasting the chosen item into the app you were in.
//!
//! The app registers the shortcuts and shows the popup or the capture overlay for whichever
//! fires; this module says what a command is, tells the features when an "action" command's key
//! goes down or up, and does the paste (`windows.rs`, `linux.rs`). On Wayland, which lets no app
//! grab keys, the desktop portal binds the shortcuts instead (`portal.rs`, driven by `Portal`).

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub mod portal;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as os;
#[cfg(windows)]
use windows as os;

/// Elsewhere, the item is only copied.
#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    pub fn foreground() -> Option<isize> {
        None
    }
    pub fn paste_into(_previous: Option<isize>) {}
}

use std::sync::Mutex;
#[cfg(target_os = "linux")]
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
};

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

/// A command to bind: its shortcut and where it shows up.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Binding {
    pub shortcut: String,
    pub surface: Surface,
    /// What the command does, for the desktop's own list of shortcuts (on Wayland).
    pub label: String,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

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

/// What the portal's thread shares with the app: each bound command's surface, and the last
/// shortcut's token.
#[cfg(target_os = "linux")]
#[derive(Default)]
struct Heard {
    /// The token the desktop sent with the last shortcut, which a window it shows needs to get the
    /// focus on Wayland; used once.
    token: Mutex<Option<String>>,
    /// Each bound command's surface, for the shortcuts the portal reports.
    surfaces: Mutex<BTreeMap<String, Surface>>,
}

/// What a pressed or released shortcut is handed to: the command, its surface and which it was.
#[cfg(target_os = "linux")]
type Trigger = Arc<dyn Fn(&str, Surface, ActionKind) + Send + Sync>;

/// Global shortcuts through the desktop portal: what binds them on Wayland, where
/// [`Portal::wanted`] says so. The portal's client starts with the first `bind`.
#[cfg(target_os = "linux")]
pub struct Portal {
    heard: Arc<Heard>,
    trigger: Trigger,
    client: OnceLock<Option<portal::Portal>>,
}

#[cfg(target_os = "linux")]
impl Portal {
    /// Whether this is a Wayland session, where only the portal gives global shortcuts.
    pub fn wanted() -> bool {
        portal::wanted()
    }

    /// `trigger` runs a command (its id, its surface, press or release) as a grabbed key would;
    /// it is called on the portal's thread.
    pub fn new(trigger: impl Fn(&str, Surface, ActionKind) + Send + Sync + 'static) -> Self {
        Self { heard: Arc::default(), trigger: Arc::new(trigger), client: OnceLock::new() }
    }

    /// Binds the shortcuts through the desktop portal, started the first time; returns the
    /// commands that aren't bound, and why. Blocks while the desktop asks the user to confirm
    /// them: call it off the main thread.
    pub fn bind(&self, bindings: BTreeMap<String, Binding>) -> BTreeMap<String, String> {
        *lock(&self.heard.surfaces) = bindings.iter().map(|(id, b)| (id.clone(), b.surface)).collect();
        let shortcuts: Vec<portal::Shortcut> = bindings
            .into_iter()
            .map(|(id, b)| portal::Shortcut { id, description: b.label, trigger: portal::trigger(&b.shortcut) })
            .collect();
        let started = self.client.get_or_init(|| {
            let (heard, trigger) = (Arc::clone(&self.heard), Arc::clone(&self.trigger));
            portal::Portal::start(crate::renamed::NEW_ID.into(), move |event| on_portal(&heard, &*trigger, event))
                .inspect_err(|e| eprintln!("island: shortcuts: {e}"))
                .ok()
        });
        match started {
            Some(portal) => portal.bind(shortcuts),
            None => shortcuts.into_iter().map(|s| (s.id, "The desktop's shortcut service couldn't start".into())).collect(),
        }
    }

    /// The token of the shortcut that asked for a window, without which Wayland desktops don't
    /// hand it the focus; taking it uses it up.
    pub fn take_token(&self) -> Option<String> {
        lock(&self.heard.token).take()
    }
}

/// A shortcut the portal reports: run as the X11 grab would, its token kept for the window it shows.
#[cfg(target_os = "linux")]
fn on_portal(heard: &Heard, trigger: &(dyn Fn(&str, Surface, ActionKind) + Send + Sync), event: portal::Event) {
    let (id, kind, token) = match event {
        portal::Event::Pressed { id, token } => (id, ActionKind::Press, token),
        portal::Event::Released { id } => (id, ActionKind::Release, None),
    };
    let Some(surface) = lock(&heard.surfaces).get(&id).copied() else { return };
    if kind == ActionKind::Press {
        *lock(&heard.token) = token;
        trigger(&id, surface, kind);
    } else if surface == Surface::Action {
        trigger(&id, surface, kind);
    }
}

/// The window that had focus before the popup or the overlay took it, to paste into afterwards.
#[derive(Default)]
pub struct Previous(Mutex<Option<isize>>);

impl Previous {
    /// Remembers who has focus now; call it just before showing the popup.
    pub fn remember(&self) {
        *lock(&self.0) = os::foreground();
    }

    /// Gives focus back and pastes (Ctrl+V) into it. It waits briefly for focus
    /// to settle: call it off the main thread, once the popup is hidden.
    pub fn paste(&self) {
        let previous = lock(&self.0).take();
        os::paste_into(previous);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_portal_shortcut_runs_its_command_and_keeps_its_token() {
        let heard = Heard::default();
        *lock(&heard.surfaces) =
            BTreeMap::from([("clip.history".to_string(), Surface::Popup), ("dictation.toggle".to_string(), Surface::Action)]);
        let ran = Mutex::new(Vec::new());
        let trigger = |id: &str, surface: Surface, kind: ActionKind| lock(&ran).push((id.to_string(), surface, kind));
        on_portal(&heard, &trigger, portal::Event::Pressed { id: "clip.history".into(), token: Some("t1".into()) });
        on_portal(&heard, &trigger, portal::Event::Released { id: "clip.history".into() });
        on_portal(&heard, &trigger, portal::Event::Released { id: "dictation.toggle".into() });
        on_portal(&heard, &trigger, portal::Event::Pressed { id: "gone".into(), token: None });
        assert_eq!(
            *lock(&ran),
            [
                ("clip.history".to_string(), Surface::Popup, ActionKind::Press),
                ("dictation.toggle".to_string(), Surface::Action, ActionKind::Release)
            ]
        );
        assert_eq!(lock(&heard.token).take().as_deref(), Some("t1"));
    }

    #[test]
    fn explains_failures_in_user_terms() {
        assert_eq!(reason("AlreadyRegistered(HotKey { .. })"), "Already used by the system or another app");
        assert_eq!(reason("FailedToRegister(\"Super+B\")"), "Already used by the system or another app");
        assert_eq!(reason("Unrecognized hotkey key"), "Not a valid shortcut");
    }
}
