//! Global shortcuts: each widget's commands, on the keys the settings give them. A command shows
//! in the popup, over a capture of the screen, or nowhere: its feature then acts on the key itself.
//! On Wayland, which lets no app grab keys, the desktop's portal binds them instead.

use std::collections::{BTreeMap, HashMap};

use ain_core::{
    Event,
    popup::{Action, ActionKind, Binding, Surface, reason},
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

/// Command id → shortcut, surface and label, for every command that has a shortcut.
pub fn bindings(entries: &[Entry], chosen: &BTreeMap<String, Option<String>>) -> BTreeMap<String, Binding> {
    let binding = |entry: &Entry| {
        let (surface, label) = (entry.command.surface, entry.command.label.to_string());
        Some((entry.id(), Binding { shortcut: shortcut_of(entry, chosen)?, surface, label }))
    };
    entries.iter().filter_map(binding).collect()
}

/// "Super+Shift+KeyB" → ["Win", "Shift", "B"], for display as keycaps.
pub fn keycaps(shortcut: &str) -> Vec<String> {
    shortcut
        .split('+')
        .map(|part| {
            let named = match part {
                "Super" => "Win",
                "Backquote" => "`",
                "ArrowLeft" => "←",
                "ArrowRight" => "→",
                "ArrowUp" => "↑",
                "ArrowDown" => "↓",
                _ => part.strip_prefix("Key").or_else(|| part.strip_prefix("Digit")).unwrap_or(part),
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
    wanted: BTreeMap<String, Binding>,
    /// Command id → why its shortcut couldn't be registered.
    pub failures: BTreeMap<String, String>,
    /// The desktop's shortcut service, which binds them on Wayland.
    #[cfg(target_os = "linux")]
    portal: Option<std::sync::Arc<ain_core::popup::Portal>>,
}

impl Global for Shortcuts {}

impl Shortcuts {
    /// Registers `wanted`, replacing what was registered before.
    fn bind(&mut self, wanted: BTreeMap<String, Binding>) {
        if wanted == self.wanted {
            return;
        }
        let Some(manager) = &self.manager else { return };
        for (hotkey, ..) in self.bound.values() {
            let _ = manager.unregister(*hotkey);
        }
        self.bound.clear();
        self.failures.clear();
        for (command, Binding { shortcut, surface, .. }) in &wanted {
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

/// The token the desktop sent with the shortcut that asks for a window, which a Wayland desktop
/// wants before it hands that window the focus; taking it uses it up.
#[cfg(target_os = "linux")]
#[allow(dead_code, reason = "GPUI has no call yet that gives a window an activation token")]
pub fn take_token(cx: &App) -> Option<String> {
    cx.try_global::<Shortcuts>()?.portal.as_ref()?.take_token()
}

/// Binds `wanted` through the desktop's portal, off the app's thread: the desktop may first ask
/// the user to confirm them. What couldn't be bound comes back as the failures.
#[cfg(target_os = "linux")]
fn bind_through_portal(cx: &mut App, wanted: BTreeMap<String, Binding>) {
    let shortcuts = cx.global::<Shortcuts>();
    let Some(portal) = shortcuts.portal.clone() else { return };
    if wanted == shortcuts.wanted {
        return;
    }
    cx.update_global::<Shortcuts, _>(|shortcuts, _| shortcuts.wanted = wanted.clone());
    let binding = cx.background_executor().spawn(async move { portal.bind(wanted) });
    cx.spawn(async move |cx| {
        let failures = binding.await;
        for (command, why) in &failures {
            eprintln!("ain: shortcut for {command}: {why}");
        }
        cx.update(|cx| cx.update_global::<Shortcuts, _>(|shortcuts, _| shortcuts.failures = failures));
    })
    .detach();
}

/// Starts the portal's side on Wayland: the shortcuts it reports run as grabbed keys do.
#[cfg(target_os = "linux")]
fn portal(cx: &mut App) -> Option<std::sync::Arc<ain_core::popup::Portal>> {
    if !ain_core::popup::Portal::wanted() {
        return None;
    }
    let (heard, hearing) = async_channel::unbounded::<(String, Surface, ActionKind)>();
    // Called on the portal's own thread: the command runs on the app's.
    let portal = ain_core::popup::Portal::new(move |command, surface, kind| _ = heard.try_send((command.to_string(), surface, kind)));
    cx.spawn(async move |cx| {
        while let Ok((command, surface, kind)) = hearing.recv().await {
            cx.update(|cx| trigger(cx, &command, surface, kind));
        }
    })
    .detach();
    Some(std::sync::Arc::new(portal))
}

/// Registers the commands' shortcuts, and keeps them in step with the settings.
pub fn init(cx: &mut App) {
    #[cfg(target_os = "linux")]
    let portal = portal(cx);
    #[cfg(target_os = "linux")]
    let grabbing = portal.is_none();
    #[cfg(not(target_os = "linux"))]
    let grabbing = true;
    // Created here, on the app's thread: the system delivers the keys to the thread that asked.
    // Not on Wayland, where no app can grab a key.
    let manager = grabbing.then(|| GlobalHotKeyManager::new().map_err(|e| eprintln!("ain: no global shortcuts: {e}")).ok()).flatten();
    let (pressed, presses) = async_channel::unbounded();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| _ = pressed.try_send(event)));
    cx.set_global(Shortcuts {
        manager,
        bound: HashMap::new(),
        wanted: BTreeMap::new(),
        failures: BTreeMap::new(),
        #[cfg(target_os = "linux")]
        portal,
    });
    let rebind = |cx: &mut App| {
        let wanted = bindings(&entries(), &cx.global::<Ain>().settings.shortcuts);
        #[cfg(target_os = "linux")]
        if cx.global::<Shortcuts>().portal.is_some() {
            return bind_through_portal(cx, wanted);
        }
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

    /// The text between the quote after `marker` and its twin (dconf quotes with either kind).
    fn quoted(text: &str, marker: &str) -> String {
        let rest = &text[text.find(marker).unwrap_or_else(|| panic!("no {marker} in {text}")) + marker.len()..];
        let quote = rest.chars().next().expect("a quote");
        rest[1..].split(quote).next().expect("a closing quote").to_string()
    }

    /// A shortcut as dconf spells it ("<Shift><Super>b") and as the catalogue does ("Super+Shift+KeyB"),
    /// told apart from the order of its modifiers: (modifiers, key).
    fn canonical(shortcut: &str, dconf: bool) -> (Vec<String>, String) {
        let parts: Vec<String> = if dconf {
            let key = shortcut.rsplit('>').next().unwrap_or_default().to_string();
            shortcut.split('>').filter_map(|part| part.strip_prefix('<')).map(str::to_string).chain([key]).collect()
        } else {
            shortcut.split('+').map(str::to_string).collect()
        };
        let (key, modifiers) = parts.split_last().expect("a key");
        let name = |part: &str| if part == "Ctrl" { "Control".to_string() } else { part.to_string() };
        let mut modifiers: Vec<String> = modifiers.iter().map(|m| name(m)).collect();
        modifiers.sort();
        let key = match key.as_str() {
            "Space" => "space".into(),
            "ArrowLeft" => "Left".into(),
            "ArrowRight" => "Right".into(),
            code => code.strip_prefix("Key").map_or_else(|| code.to_string(), str::to_lowercase),
        };
        (modifiers, key)
    }

    /// The VM tests grant the shortcuts the app binds beforehand (`vmtest/guest/shortcuts.dconf`):
    /// when one is missing, the portal shows its "Add Keyboard Shortcuts" dialog at every start,
    /// nothing is bound and nine of the desktop checks fail (it happened with `overview.show`).
    #[test]
    fn the_vm_tests_grant_every_shortcut_the_app_binds() {
        let fixture = include_str!("../../../vmtest/guest/shortcuts.dconf");
        let line = fixture.lines().find(|line| line.starts_with("shortcuts=")).expect("the shortcuts line");
        let granted: BTreeMap<String, (String, (Vec<String>, String))> = line["shortcuts=[(".len()..]
            .split("}), (")
            .map(|entry| {
                // Each piece starts with the quoted id ("'palette.open', {…").
                let id = entry[1..].split('\'').next().unwrap_or_default().to_string();
                let accelerator = quoted(entry, "<[");
                (id, (quoted(entry, "'description': <"), canonical(&accelerator, true)))
            })
            .collect();
        let wanted: BTreeMap<String, (String, (Vec<String>, String))> = bindings(&entries(), &BTreeMap::new())
            .into_iter()
            .map(|(id, binding)| (id, (binding.label, canonical(&binding.shortcut, false))))
            .collect();
        assert_eq!(
            granted, wanted,
            "vmtest/guest/shortcuts.dconf is out of date: answer the portal's dialog once on a test VM and save `dconf dump /org/gnome/settings-daemon/global-shortcuts/` (vmtest/README.md)"
        );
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
        let talk = Binding { shortcut: "Ctrl+Alt+KeyT".into(), surface: Surface::Action, label: "Talk".into() };
        assert_eq!(bindings(&entries, &chosen), BTreeMap::from([("demo.talk".to_string(), talk)]));
    }

    #[test]
    fn binds_only_commands_that_have_a_shortcut_with_what_they_do() {
        let history = Binding { shortcut: "Super+Shift+KeyB".into(), surface: Surface::Popup, label: "History".into() };
        assert_eq!(bindings(&demo(), &BTreeMap::new()), BTreeMap::from([("demo.history".to_string(), history)]));
    }

    #[test]
    fn shows_shortcuts_as_keycaps() {
        assert_eq!(keycaps("Super+Shift+KeyB"), ["Win", "Shift", "B"]);
        assert_eq!(keycaps("Super+Alt+Digit4"), ["Win", "Alt", "4"]);
        assert_eq!(keycaps("Ctrl+Alt+Super+ArrowLeft"), ["Ctrl", "Alt", "Win", "←"]);
        assert_eq!(keycaps("Ctrl+ArrowUp"), ["Ctrl", "↑"]);
        assert_eq!(keycaps("F5"), ["F5"]);
    }

    #[test]
    fn stored_shortcuts_are_ones_the_system_understands() {
        for shortcut in ["Super+Shift+KeyB", "Super+Alt+KeyS", "Ctrl+Alt+Digit1", "F9", "Ctrl+Backquote"] {
            assert!(shortcut.parse::<HotKey>().is_ok(), "{shortcut}");
        }
    }
}
