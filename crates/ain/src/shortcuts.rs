//! Global shortcuts: each widget's commands, on the keys the settings give them. A command shows
//! in the popup, over a capture of the screen, or nowhere: its feature then acts on the key itself.

use std::collections::{BTreeMap, HashMap};

use ain_core::{
    Event,
    popup::{Action, ActionKind, Surface, reason},
};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use gpui_kit::{App, BorrowAppContext, Global};

use crate::{
    app::Ain,
    widget::{self, Command, Meta},
};

/// A command with the widget it belongs to.
#[derive(Clone, Copy)]
pub struct Entry {
    pub widget: &'static Meta,
    pub command: &'static Command,
}

impl Entry {
    /// Its full id: `<widget>.<command>`.
    pub fn id(&self) -> String {
        format!("{}.{}", self.widget.id, self.command.id)
    }
}

/// Every command of every widget.
pub fn entries() -> Vec<Entry> {
    widget::CATALOGUE.iter().flat_map(|widget| widget.commands.iter().map(move |command| Entry { widget, command })).collect()
}

/// The shortcut in effect: the user's choice if they made one (`None` = turned off), else the default.
pub fn shortcut_of(entry: &Entry, chosen: &BTreeMap<String, Option<String>>) -> Option<String> {
    match chosen.get(&entry.id()) {
        Some(choice) => choice.clone(),
        None => entry.command.shortcut.map(str::to_string),
    }
}

/// Command id → shortcut and surface, for every command that has a shortcut.
pub fn bindings(entries: &[Entry], chosen: &BTreeMap<String, Option<String>>) -> BTreeMap<String, (String, Surface)> {
    entries.iter().filter_map(|entry| Some((entry.id(), (shortcut_of(entry, chosen)?, entry.command.surface)))).collect()
}

/// "Super+Shift+KeyB" → ["Win", "Shift", "B"] (["Cmd", "Shift", "B"] on macOS), for display as keycaps.
pub fn keycaps(shortcut: &str, mac: bool) -> Vec<String> {
    shortcut
        .split('+')
        .map(|part| {
            let named = match (part, mac) {
                ("Super", true) => "Cmd",
                ("Ctrl", true) => "Control",
                ("Alt", true) => "Option",
                ("Super", false) => "Win",
                ("Backquote", _) => "`",
                _ => part.strip_prefix("Key").or_else(|| part.strip_prefix("Digit")).or_else(|| part.strip_prefix("Arrow")).unwrap_or(part),
            };
            named.to_string()
        })
        .collect()
}

/// The shortcuts registered with the system, and those that couldn't be.
pub struct Shortcuts {
    manager: Option<GlobalHotKeyManager>,
    /// By hotkey id: the command it runs.
    bound: HashMap<u32, (HotKey, String, Surface)>,
    /// What was last asked for, to register again only when it changes.
    wanted: BTreeMap<String, (String, Surface)>,
    /// Command id → why its shortcut couldn't be registered.
    pub failures: BTreeMap<String, String>,
}

impl Global for Shortcuts {}

impl Shortcuts {
    /// Registers `wanted`, replacing what was registered before.
    fn bind(&mut self, wanted: BTreeMap<String, (String, Surface)>) {
        if wanted == self.wanted {
            return;
        }
        let Some(manager) = &self.manager else { return };
        for (hotkey, ..) in self.bound.values() {
            let _ = manager.unregister(*hotkey);
        }
        self.bound.clear();
        self.failures.clear();
        for (command, (shortcut, surface)) in &wanted {
            let registered = shortcut.parse::<HotKey>().map_err(|e| e.to_string()).and_then(|hotkey| {
                manager.register(hotkey).map_err(|e| format!("{e:?} {e}"))?;
                Ok(hotkey)
            });
            match registered {
                Ok(hotkey) => _ = self.bound.insert(hotkey.id(), (hotkey, command.clone(), *surface)),
                Err(e) => _ = self.failures.insert(command.clone(), reason(&e)),
            }
        }
        for (command, why) in &self.failures {
            eprintln!("ain: shortcut for {command}: {why}");
        }
        self.wanted = wanted;
    }
}

/// Runs a command: the popup at once, a capture then the overlay, or an action its feature hears.
pub fn trigger(cx: &mut App, command: &str, surface: Surface, kind: ActionKind) {
    match surface {
        Surface::Action => Action { command: command.to_string(), kind }.emit(&cx.global::<Ain>().services.core),
        // The popup and the capture overlay only open on a press.
        Surface::Popup | Surface::Screen if kind == ActionKind::Release => {}
        Surface::Popup | Surface::Screen => crate::surfaces::show(cx, command, surface),
    }
}

/// For trying a command without its keys (taken by an installed AiN, or on Wayland): the command
/// named by `AIN_TRY_COMMAND`, e.g. "clipboard.history", runs once, two seconds after the app starts.
fn try_at_start(cx: &mut App) {
    let Some(id) = std::env::var("AIN_TRY_COMMAND").ok().filter(|id| !id.is_empty()) else { return };
    let Some(entry) = entries().into_iter().find(|entry| entry.id() == id) else {
        return eprintln!("ain: AIN_TRY_COMMAND names no command: {id}");
    };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
        cx.update(|cx| trigger(cx, &id, entry.command.surface, ActionKind::Tap));
    })
    .detach();
}

/// Registers the commands' shortcuts, and keeps them in step with the settings.
pub fn init(cx: &mut App) {
    // Created here, on the app's thread: the system delivers the keys to the thread that asked.
    let manager = GlobalHotKeyManager::new().map_err(|e| eprintln!("ain: no global shortcuts: {e}")).ok();
    let (pressed, presses) = async_channel::unbounded();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| _ = pressed.try_send(event)));
    cx.set_global(Shortcuts { manager, bound: HashMap::new(), wanted: BTreeMap::new(), failures: BTreeMap::new() });
    let rebind = |cx: &mut App| {
        let wanted = bindings(&entries(), &cx.global::<Ain>().settings.shortcuts);
        cx.update_global::<Shortcuts, _>(|shortcuts, _| shortcuts.bind(wanted));
    };
    rebind(cx);
    cx.observe_global::<Ain>(rebind).detach();
    try_at_start(cx);
    cx.spawn(async move |cx| {
        while let Ok(event) = presses.recv().await {
            cx.update(|cx| {
                let Some((_, command, surface)) = cx.global::<Shortcuts>().bound.get(&event.id).cloned() else { return };
                let kind = if event.state == HotKeyState::Pressed { ActionKind::Press } else { ActionKind::Release };
                trigger(cx, &command, surface, kind);
            });
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDGET: Meta = Meta {
        commands: &[
            Command { id: "history", label: "History", description: "", shortcut: Some("Super+Shift+KeyB"), surface: Surface::Popup },
            Command { id: "talk", label: "Talk", description: "", shortcut: None, surface: Surface::Action },
        ],
        ..Meta::new("demo", "Demo", "", "", |_| unreachable!())
    };

    fn demo() -> Vec<Entry> {
        WIDGET.commands.iter().map(|command| Entry { widget: &WIDGET, command }).collect()
    }

    #[test]
    fn the_users_choice_wins_over_the_default() {
        let entries = demo();
        let mut chosen = BTreeMap::new();
        assert_eq!(shortcut_of(&entries[0], &chosen).as_deref(), Some("Super+Shift+KeyB"));
        assert_eq!(shortcut_of(&entries[1], &chosen), None);
        chosen.insert("demo.history".to_string(), None);
        chosen.insert("demo.talk".to_string(), Some("Ctrl+Alt+KeyT".to_string()));
        assert_eq!(shortcut_of(&entries[0], &chosen), None, "turned off");
        assert_eq!(
            bindings(&entries, &chosen),
            BTreeMap::from([("demo.talk".to_string(), ("Ctrl+Alt+KeyT".to_string(), Surface::Action))])
        );
    }

    #[test]
    fn shows_shortcuts_as_keycaps() {
        assert_eq!(keycaps("Super+Shift+KeyB", false), ["Win", "Shift", "B"]);
        assert_eq!(keycaps("Super+Alt+Digit4", true), ["Cmd", "Option", "4"]);
        assert_eq!(keycaps("Ctrl+ArrowUp", false), ["Ctrl", "Up"]);
        assert_eq!(keycaps("F5", false), ["F5"]);
    }

    #[test]
    fn stored_shortcuts_are_ones_the_system_understands() {
        for shortcut in ["Super+Shift+KeyB", "Super+Alt+KeyS", "Ctrl+Alt+Digit1", "F9", "Ctrl+Backquote"] {
            assert!(shortcut.parse::<HotKey>().is_ok(), "{shortcut}");
        }
    }
}
