//! Zones, as PowerToys' FancyZones has them: a layout of zones on every screen, and windows
//! snapped into them by dragging them with Shift held (Ctrl spans several zones), from a zone
//! picker (a zone's number, or a click), or by a shortcut to the next or previous zone, on to the
//! next screen. Each OS reads the pointer and moves windows its own way (`windows.rs`,
//! `linux.rs`); where none can, zones report so and do nothing.
//!
//! One worker thread owns the OS backend: it follows the pointer while a window is dragged, runs
//! the shortcuts, and says what the zones overlay shows; the app's overlay window only draws
//! what it is sent.

mod drag;
#[cfg(target_os = "linux")]
mod gnome;
mod layout;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as os;
#[cfg(windows)]
use windows as os;

/// Elsewhere no window can be moved.
#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    use super::{Desktop, Monitor, Support};

    pub fn open() -> Option<Box<dyn Desktop>> {
        None
    }
    pub fn support() -> Support {
        Support { moves: false, drags: false, note: Some("Zones can't move windows on this system.".into()), install: false }
    }
    pub fn install_helper() -> std::io::Result<()> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
    pub fn monitors() -> Vec<Monitor> {
        Vec::new()
    }
}

use std::{sync::Arc, thread, time::Duration};

use serde_json::Value;

use self::drag::{Activation, Effect, Tracker};
pub use self::layout::{Frac, MAX_ZONES, Rect, Template};
use crate::{
    Core, Event, Res,
    common::{
        live::Live,
        worker::{self, Worker},
    },
    popup::{self, ActionKind},
    settings::{self, SettingsChanged},
};

pub const FEATURE: &str = "zones";
/// While a window is pressed or dragged, the pointer is looked at this often…
const DRAGGING: Duration = Duration::from_millis(15);
/// …and otherwise this often, to see a press.
const WATCHING: Duration = Duration::from_millis(45);
/// With nothing to watch (dragging is off, or windows can't be moved here), the worker just
/// waits for the shortcuts.
const RESTING: Duration = Duration::from_secs(5);
/// The window manager ends its own move once the button is up; ours comes after it.
const SETTLE: Duration = Duration::from_millis(40);
/// How near a zone the pointer still picks it, in logical pixels, when the spacing is smaller.
const REACH: f64 = 12.0;

/// A window, as the OS backend names it: a window handle or an X11 window.
pub type Handle = isize;

/// Where the pointer is, in the desktop's coordinates, and what is held down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pointer {
    pub x: i32,
    pub y: i32,
    /// The primary button.
    pub pressed: bool,
    pub shift: bool,
    pub ctrl: bool,
}

/// What zones need of the desktop.
pub trait Desktop {
    /// The pointer, or `None` when the system won't say.
    fn pointer(&mut self) -> Option<Pointer>;
    /// The window the user is in, unless it is ours or one that can't be moved (the desktop, a
    /// panel, a dialog that can't be resized).
    fn focused(&mut self) -> Option<Handle>;
    /// Its visible frame, without invisible borders or shadows.
    fn frame(&mut self, window: Handle) -> Option<Rect>;
    /// Moves and resizes it so its visible frame is `to`, out of maximized first.
    fn place(&mut self, window: Handle, to: Rect) -> Result<(), String>;
    /// Gives it the focus.
    fn activate(&mut self, window: Handle);
}

/// A monitor, as the OS backend reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    /// What windows may use of it (without the taskbar or panels), in physical pixels.
    pub work: Rect,
    /// Physical pixels per logical pixel.
    pub scale: f64,
}

/// What zones can do on this system, for Settings to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Support {
    /// Whether windows can be moved at all.
    pub moves: bool,
    /// Whether dragging a window can show the zones.
    pub drags: bool,
    /// What to know or do first, e.g. a permission to give.
    pub note: Option<String>,
    /// Whether the desktop needs a helper `install_helper` can put in place (GNOME on Wayland).
    pub install: bool,
}

/// A zone as the overlay draws it: logical pixels from the overlay's top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zone {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// What the overlay shows, sent on every change.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OverlayChanged {
    pub zones: Vec<Zone>,
    /// The zones lit up: under the pointer, or spanned.
    pub lit: Vec<u32>,
    /// The zone picker: zones to click or to pick by number, rather than a drag's.
    pub picking: bool,
    /// Which screen of how many, when the picker can move between several.
    pub screen: u32,
    pub screens: u32,
    /// The work area the overlay covers, in physical pixels; `None` while there is nothing to show.
    pub area: Option<Rect>,
    /// Physical pixels per pixel the zones are counted in.
    pub unit: f64,
}
impl Event for OverlayChanged {}

/// The zones settings, read with the app's defaults.
#[derive(Debug, Clone, PartialEq)]
struct Config {
    template: Template,
    count: u32,
    /// Between zones and around them, in logical pixels.
    spacing: u32,
    drag: Activation,
    /// Side-by-side layouts stack on portrait screens.
    rotate: bool,
    /// The next-zone shortcut goes on to the next screen.
    across: bool,
}

impl Config {
    fn read(settings: &Value) -> Self {
        let get = |key| settings::option(settings, FEATURE, key);
        let flag = |key, default| get(key).and_then(Value::as_bool).unwrap_or(default);
        // Settings saves its sliders' numbers as floats.
        let number = |key| get(key).and_then(Value::as_f64).filter(|n| n.is_finite() && *n >= 0.0).map(|n| n.round() as u64);
        Self {
            template: get("template").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or(Template::PriorityGrid),
            count: number("count").map_or(3, |n| n.clamp(1, MAX_ZONES.into()) as u32),
            spacing: number("spacing").map_or(16, |n| n.min(64) as u32),
            drag: match get("drag").and_then(Value::as_str) {
                Some("always") => Activation::Always,
                Some("off") => Activation::Off,
                _ => Activation::Shift,
            },
            rotate: flag("rotate", true),
            across: flag("across", true),
        }
    }
}

/// A monitor's zones, and where the overlay covers it.
#[derive(Debug, Clone, PartialEq)]
struct Screen {
    zones: drag::Zones,
    /// Physical pixels per logical pixel of the overlay.
    unit: f64,
}

impl Screen {
    fn new(monitor: &Monitor, config: &Config) -> Self {
        let (area, scale) = (monitor.work, monitor.scale);
        let portrait = config.rotate && area.h > area.w;
        let spacing = (f64::from(config.spacing) * scale).round() as i32;
        let zones = layout::fit(area, &layout::fractions(config.template, config.count, portrait), spacing);
        let reach = spacing.max((REACH * scale).round() as i32);
        Self { zones: drag::Zones { area, zones, reach }, unit: scale }
    }

    /// Its zones as the overlay draws them.
    fn logical(&self) -> Vec<Zone> {
        let area = self.zones.area;
        let logical = |v: i32| f64::from(v) / self.unit;
        self.zones
            .zones
            .iter()
            .map(|z| Zone { x: logical(z.x - area.x), y: logical(z.y - area.y), w: logical(z.w), h: logical(z.h) })
            .collect()
    }
}

/// Every monitor, left to right.
fn screens(config: &Config) -> Vec<Screen> {
    let mut monitors = os::monitors();
    monitors.sort_by_key(|m| (m.work.x, m.work.y));
    monitors.iter().map(|m| Screen::new(m, config)).collect()
}

enum Command {
    Configure(Config),
    /// To the next zone (`true`) or the previous one.
    Move(bool),
    Pick,
    Snap(usize),
    /// The picker moves this many screens on.
    Screen(i32),
    /// Closes the picker; `true` gives the focus back to the window it was for.
    Cancel(bool),
}

/// The zone picker under way: the window it moves, and the screen it shows.
struct Pick {
    window: Handle,
    screens: Vec<Screen>,
    screen: usize,
}

/// The worker's state, on its own thread.
struct State {
    core: Core,
    desktop: Option<Box<dyn Desktop>>,
    config: Config,
    tracker: Tracker,
    /// The screens as they were when the drag under way started.
    dragged: Vec<Screen>,
    pick: Option<Pick>,
    overlay: Arc<Live<OverlayChanged>>,
}

fn report(what: &str, result: Result<(), impl std::fmt::Display>) {
    if let Err(e) = result {
        eprintln!("island: zones: {what}: {e}");
    }
}

impl State {
    /// Runs a command, or looks at the pointer; returns how long until the next look.
    fn step(&mut self, command: Option<Command>) -> Duration {
        match command {
            None => self.look(),
            Some(Command::Configure(config)) => self.config = config,
            Some(Command::Move(forward)) => self.move_focused(forward),
            Some(Command::Pick) => self.open_picker(),
            Some(Command::Snap(zone)) => self.snap(zone),
            Some(Command::Screen(by)) => self.pick_screen(by),
            Some(Command::Cancel(refocus)) => self.close_picker(refocus),
        }
        if self.desktop.is_none() || self.config.drag == Activation::Off || self.pick.is_some() {
            RESTING
        } else if self.tracker.busy() {
            DRAGGING
        } else {
            WATCHING
        }
    }

    /// Follows the pointer, for a window being dragged.
    fn look(&mut self) {
        if self.pick.is_some() {
            return;
        }
        let Self { desktop, config, tracker, dragged, .. } = self;
        let Some(desktop) = desktop.as_deref_mut() else { return };
        let effects = tracker.step(desktop, config.drag, || {
            *dragged = screens(config);
            dragged.iter().map(|s| s.zones.clone()).collect()
        });
        for effect in effects {
            match effect {
                Effect::Show(lit) => {
                    if let Some(screen) = self.dragged.get(lit.screen).cloned() {
                        let lit = lit.lit.iter().map(|&i| i as u32).collect();
                        self.present(&screen, lit, false, (0, 0));
                    }
                }
                Effect::Hide => self.hide(),
                Effect::Snap { window, to } => {
                    thread::sleep(SETTLE);
                    if let Some(desktop) = self.desktop.as_deref_mut() {
                        report("snap", desktop.place(window, to));
                    }
                }
            }
        }
    }

    /// The window the user is in, with its frame, the screens and the one it is on.
    fn focused(&mut self) -> Option<(Handle, Rect, Vec<Screen>, usize)> {
        let desktop = self.desktop.as_deref_mut()?;
        let window = desktop.focused()?;
        let frame = desktop.frame(window)?;
        let screens = screens(&self.config);
        let areas: Vec<Rect> = screens.iter().map(|s| s.zones.area).collect();
        let on = layout::screen_of(&areas, &frame);
        Some((window, frame, screens, on))
    }

    fn move_focused(&mut self, forward: bool) {
        let Some((window, frame, screens, on)) = self.focused() else { return };
        let zones: Vec<Vec<Rect>> = screens.iter().map(|s| s.zones.zones.clone()).collect();
        let Some((s, z)) = layout::step(&zones, on, &frame, forward, self.config.across) else { return };
        if let Some(desktop) = self.desktop.as_deref_mut() {
            report("move", desktop.place(window, zones[s][z]));
        }
    }

    fn open_picker(&mut self) {
        if self.pick.is_some() {
            return self.pick_screen(1);
        }
        let Some((window, _, screens, screen)) = self.focused() else { return };
        self.pick = Some(Pick { window, screens, screen });
        self.show_picker();
    }

    fn show_picker(&mut self) {
        let Some(pick) = &self.pick else { return };
        let Some(screen) = pick.screens.get(pick.screen).cloned() else { return };
        let at = (pick.screen as u32, pick.screens.len() as u32);
        self.present(&screen, Vec::new(), true, at);
    }

    fn pick_screen(&mut self, by: i32) {
        if let Some(pick) = &mut self.pick {
            let count = pick.screens.len() as i32;
            pick.screen = (pick.screen as i32 + by).rem_euclid(count.max(1)) as usize;
        }
        self.show_picker();
    }

    fn snap(&mut self, zone: usize) {
        let Some(pick) = self.pick.take() else { return };
        self.hide();
        let Some(desktop) = self.desktop.as_deref_mut() else { return };
        if let Some(to) = pick.screens.get(pick.screen).and_then(|s| s.zones.zones.get(zone)) {
            report("snap", desktop.place(pick.window, *to));
        }
        desktop.activate(pick.window);
    }

    fn close_picker(&mut self, refocus: bool) {
        let Some(pick) = self.pick.take() else { return };
        self.hide();
        if let (true, Some(desktop)) = (refocus, self.desktop.as_deref_mut()) {
            desktop.activate(pick.window);
        }
    }

    /// Says what the overlay draws over `screen`: passively for a drag (no focus, clicks go
    /// through), focused for the picker.
    fn present(&mut self, screen: &Screen, lit: Vec<u32>, picking: bool, (at, of): (u32, u32)) {
        let area = Some(screen.zones.area);
        self.show(OverlayChanged { zones: screen.logical(), lit, picking, screen: at, screens: of, area, unit: screen.unit });
    }

    fn hide(&mut self) {
        self.show(OverlayChanged::default());
    }

    fn show(&mut self, content: OverlayChanged) {
        if self.overlay.set(content.clone()) {
            content.emit(&self.core);
        }
    }
}

/// Zones' handle: what Settings and the overlay ask of them.
pub struct Zones {
    worker: Worker<Command>,
    overlay: Arc<Live<OverlayChanged>>,
}

impl Zones {
    fn send(&self, command: Command) -> Res<()> {
        self.worker.send(command)
    }

    /// What the overlay shows now; it follows `OverlayChanged` after.
    pub fn overlay(&self) -> OverlayChanged {
        self.overlay.get()
    }

    /// The picker's choice: snaps the window to the zone at `zone` (from 0).
    pub fn snap(&self, zone: u32) -> Res<()> {
        self.send(Command::Snap(zone as usize))
    }

    /// Shows the picker on another screen, `by` screens on (negative: back).
    pub fn screen(&self, by: i32) -> Res<()> {
        self.send(Command::Screen(by))
    }

    /// Closes the picker without moving anything, giving the focus back to the window it was for
    /// unless the user went to another (`refocus` false).
    pub fn cancel(&self, refocus: bool) -> Res<()> {
        self.send(Command::Cancel(refocus))
    }
}

/// What zones can do here: Settings says it under the layout.
pub fn support() -> Support {
    os::support()
}

/// Installs what the desktop needs for zones to move windows: on GNOME, AiN's GNOME Shell
/// extension, which starts at the next login. It writes files and runs `gsettings`: call it off
/// the main thread.
pub fn install_helper() -> Res<()> {
    Ok(os::install_helper()?)
}

/// A layout's zones, as fractions of a screen, for Settings to draw.
pub fn layout(template: Template, count: u32, portrait: bool) -> Vec<Frac> {
    layout::fractions(template, count, portrait)
}

/// The command a shortcut press asks for, if it is one of ours.
fn command_for(action: &popup::Action) -> Option<Command> {
    if action.kind == ActionKind::Release {
        return None;
    }
    match action.command.strip_prefix("zones.")? {
        "next" => Some(Command::Move(true)),
        "previous" => Some(Command::Move(false)),
        "pick" => Some(Command::Pick),
        _ => None,
    }
}

pub fn init(core: &Core) -> Res<Arc<Zones>> {
    let overlay = Arc::new(Live::new(OverlayChanged::default()));
    let (handle, live) = (core.clone(), Arc::clone(&overlay));
    let config = Config::read(&settings::current(core));
    let worker = worker::spawn_paced(
        "zones",
        WATCHING,
        move || State {
            core: handle,
            desktop: os::open(),
            config,
            tracker: Tracker::default(),
            dragged: Vec::new(),
            pick: None,
            overlay: live,
        },
        State::step,
    )?;
    let zones = core.manage(Zones { worker, overlay });
    let handle = Arc::clone(&zones);
    SettingsChanged::listen_any(core, move |event| report("settings", handle.send(Command::Configure(Config::read(&event.0)))));
    let handle = Arc::clone(&zones);
    popup::Action::listen_any(core, move |action| {
        if let Some(command) = command_for(action) {
            report("shortcut", handle.send(command));
        }
    });
    Ok(zones)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_settings_with_the_apps_defaults() {
        let defaults = Config::read(&Value::Null);
        assert_eq!(
            defaults,
            Config { template: Template::PriorityGrid, count: 3, spacing: 16, drag: Activation::Shift, rotate: true, across: true }
        );
        let set = json!({ "options": { "zones": { "template": "grid", "count": 99, "spacing": 500, "drag": "off", "rotate": false } } });
        let config = Config::read(&set);
        assert_eq!(
            (config.template, config.count, config.spacing, config.drag, config.rotate),
            (Template::Grid, MAX_ZONES, 64, Activation::Off, false)
        );
        assert_eq!(Config::read(&json!({ "options": { "zones": { "template": "spiral" } } })).template, Template::PriorityGrid);
        let floats = Config::read(&json!({ "options": { "zones": { "count": 4.0, "spacing": 8.0 } } }));
        assert_eq!((floats.count, floats.spacing), (4, 8), "as the settings window saves a slider");
    }

    #[test]
    fn fits_zones_to_a_screen_in_the_desktops_units() {
        let config = Config { template: Template::Columns, count: 2, spacing: 10, ..Config::read(&Value::Null) };
        let screen = Screen::new(&Monitor { work: Rect::new(0, 0, 2000, 1000), scale: 2.0 }, &config);
        assert_eq!(screen.zones.area, Rect::new(0, 0, 2000, 1000), "in physical pixels");
        let logical = screen.logical();
        assert_eq!(logical.iter().map(|z| (z.x, z.w)).collect::<Vec<_>>(), [(10.0, 485.0), (505.0, 485.0)], "the same in logical pixels");
        let portrait = Screen::new(&Monitor { work: Rect::new(0, 0, 1000, 2000), scale: 1.0 }, &config);
        assert!(portrait.zones.zones[1].y > portrait.zones.zones[0].y, "columns stack on a portrait screen");
    }

    #[test]
    fn hears_only_its_own_shortcuts_when_pressed() {
        let action = |command: &str, kind| popup::Action { command: command.into(), kind };
        assert!(matches!(command_for(&action("zones.next", ActionKind::Press)), Some(Command::Move(true))));
        assert!(matches!(command_for(&action("zones.previous", ActionKind::Tap)), Some(Command::Move(false))));
        assert!(matches!(command_for(&action("zones.pick", ActionKind::Press)), Some(Command::Pick)));
        assert!(command_for(&action("zones.pick", ActionKind::Release)).is_none());
        assert!(command_for(&action("dictation.toggle", ActionKind::Press)).is_none());
    }

    /// A desktop with one window on one screen, which records where the window is put.
    struct Fake {
        frame: Rect,
        activated: std::sync::mpsc::Sender<Handle>,
    }

    impl Desktop for Fake {
        fn pointer(&mut self) -> Option<Pointer> {
            Some(Pointer::default())
        }
        fn focused(&mut self) -> Option<Handle> {
            Some(7)
        }
        fn frame(&mut self, _: Handle) -> Option<Rect> {
            Some(self.frame)
        }
        fn place(&mut self, _: Handle, to: Rect) -> Result<(), String> {
            self.frame = to;
            Ok(())
        }
        fn activate(&mut self, window: Handle) {
            let _ = self.activated.send(window);
        }
    }

    fn picking(screens: usize) -> (State, std::sync::mpsc::Receiver<Handle>, async_channel::Receiver<OverlayChanged>) {
        let core = Core::new(crate::Paths::under(std::path::Path::new("unused")));
        let shown = core.watch::<OverlayChanged>();
        let (activated, activations) = std::sync::mpsc::channel();
        let config = Config { template: Template::Columns, count: 2, spacing: 0, ..Config::read(&Value::Null) };
        let screens: Vec<Screen> =
            (0..screens as i32).map(|i| Screen::new(&Monitor { work: Rect::new(i * 1000, 0, 1000, 500), scale: 1.0 }, &config)).collect();
        let mut state = State {
            core,
            desktop: Some(Box::new(Fake { frame: Rect::new(10, 10, 300, 200), activated })),
            config,
            tracker: Tracker::default(),
            dragged: Vec::new(),
            pick: Some(Pick { window: 7, screens, screen: 0 }),
            overlay: Arc::new(Live::new(OverlayChanged::default())),
        };
        state.show_picker();
        (state, activations, shown)
    }

    #[test]
    fn the_picker_shows_a_screens_zones_and_moves_between_screens() {
        let (mut state, _, shown) = picking(2);
        let first = shown.try_recv().unwrap();
        assert_eq!((first.picking, first.screen, first.screens, first.area), (true, 0, 2, Some(Rect::new(0, 0, 1000, 500))));
        assert_eq!(first.zones.len(), 2);
        assert_eq!(state.step(Some(Command::Screen(1))), RESTING, "nothing to watch while picking");
        assert_eq!(shown.try_recv().unwrap().area, Some(Rect::new(1000, 0, 1000, 500)));
        state.step(Some(Command::Screen(1)));
        assert_eq!(shown.try_recv().unwrap().screen, 0, "around to the first");
        state.step(Some(Command::Screen(-1)));
        assert_eq!(shown.try_recv().unwrap().screen, 1);
        // The shortcut again, while the picker is up, goes on to the next screen.
        state.step(Some(Command::Pick));
        assert_eq!(shown.try_recv().unwrap().screen, 0);
    }

    #[test]
    fn the_picker_snaps_the_window_then_gives_it_the_focus() {
        let (mut state, activations, shown) = picking(2);
        state.step(Some(Command::Screen(1)));
        state.step(Some(Command::Snap(1)));
        assert_eq!(state.desktop.as_deref_mut().and_then(|d| d.frame(7)), Some(Rect::new(1500, 0, 500, 500)));
        assert_eq!(activations.try_recv(), Ok(7));
        let last = std::iter::from_fn(|| shown.try_recv().ok()).last().unwrap();
        assert_eq!(last, OverlayChanged::default(), "the overlay goes");
        assert!(state.pick.is_none());
        // Nothing is picking any more: a late choice moves nothing.
        state.step(Some(Command::Snap(0)));
        assert_eq!(state.desktop.as_deref_mut().and_then(|d| d.frame(7)), Some(Rect::new(1500, 0, 500, 500)));
    }

    #[test]
    fn cancelling_the_picker_moves_nothing_and_refocuses_only_when_asked() {
        let (mut state, activations, _) = picking(1);
        state.step(Some(Command::Cancel(false)));
        assert!(state.pick.is_none() && activations.try_recv().is_err(), "the user went elsewhere: the focus stays there");
        assert_eq!(state.overlay.get(), OverlayChanged::default());
        let (mut state, activations, _) = picking(1);
        state.step(Some(Command::Cancel(true)));
        assert_eq!(activations.try_recv(), Ok(7));
        assert_eq!(state.desktop.as_deref_mut().and_then(|d| d.frame(7)), Some(Rect::new(10, 10, 300, 200)));
    }
}
