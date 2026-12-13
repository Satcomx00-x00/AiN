//! The island's window, per platform: one transparent, undecorated window on top of everything,
//! at the top center of the screen, that never takes focus and never moves or resizes. Only the
//! part where the pill is drawn takes the pointer; the rest lets clicks through.

use std::{
    cell::Cell,
    sync::{Arc, Mutex},
};

use ain_core::island::input::{Area, INPUT_MARGIN, area_rect, input_rect};
use gpui_kit::{App, Bounds, Pixels, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, point, px, size};

use super::reveal::AutoHide;
use crate::{geometry::Size, screens::Place};

/// The part of the window that takes the pointer: `size`, centered at the window's top.
type Region = Arc<Mutex<Size>>;
/// The Hidden style's rule, when that style is chosen.
type Rule = Arc<Mutex<Option<AutoHide>>>;
/// The parts of the window that take the pointer besides the pill (notification bubbles), from
/// the window's top left.
pub type Extra = Arc<Mutex<Vec<Bounds<Pixels>>>>;

/// What the platform tells about the pointer, where it watches it itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code, reason = "only Windows watches the cursor for more than the Hidden style"))]
pub enum Pointer {
    /// It came over the pill (true) or left it (false).
    Over(bool),
    /// The auto-hide rule shows (true) or hides (false) the pill.
    Shown(bool),
    /// It came over one of the extra parts (by its place in the list given to `set_extra`), or left them.
    Card(Option<usize>),
}

pub struct Native {
    region: Region,
    extra: Extra,
    canvas: Size,
    rule: Rule,
    /// The Hidden style tucked the pill away: where the window's input is shaped, none of it takes the pointer.
    hidden: Cell<bool>,
    /// The window doesn't take the pointer where it was last told to yet: to tell it again.
    unshaped: Cell<bool>,
    /// Where the platform watches the pointer itself, what it says; without it the pill never hides.
    pub pointer: Option<async_channel::Receiver<Pointer>>,
    /// Whether the platform says when the pointer is over the pill or a bubble; elsewhere the
    /// view's own hover events do.
    pub watches_hover: bool,
}

/// How the app should reach the display, where there is a choice to make: call it before the app
/// starts. On GNOME the island goes through XWayland, since a Wayland window there can be neither
/// placed nor kept above others (GNOME has no layer-shell), while an X11 one can.
#[cfg(target_os = "linux")]
pub fn windowing() -> Option<gpui_kit::WindowingRequest> {
    let mut environment = gpui_kit::GraphicalEnvironment::detect();
    let gnome = environment
        .current_desktop
        .as_ref()
        .and_then(|desktop| desktop.to_str())
        .is_some_and(|desktop| desktop.split(':').any(|name| name.eq_ignore_ascii_case("gnome")));
    let set = |value: &Option<std::ffi::OsString>| value.as_ref().is_some_and(|value| !value.is_empty());
    if !(gnome && set(&environment.wayland_display) && set(&environment.x11_display)) {
        return None;
    }
    environment.wayland_display = None;
    os::X11.store(true, std::sync::atomic::Ordering::Relaxed);
    Some(gpui_kit::WindowingRequest::Windowed(environment))
}

/// For trying a build beside an installed AiN: how much lower on the screen the island sits, in pixels.
fn lowered() -> f32 {
    std::env::var("AIN_ISLAND_TOP").ok().and_then(|top| top.parse().ok()).unwrap_or(0.0)
}

/// The options of a window `canvas` big, at the top center of the screen the pill sits on.
pub fn options(cx: &App, canvas: Size) -> WindowOptions {
    let display = crate::screens::display(cx);
    let screen = display.as_ref().map(|display| display.bounds());
    let left = screen.map_or(px(0.0), |screen| screen.origin.x + (screen.size.width - px(canvas.width)) / 2.0);
    let inset = os::top_inset(screen.map(|screen| f32::from(screen.size.width)));
    let top = screen.map_or(px(0.0), |screen| screen.origin.y) + px(lowered() + inset);
    WindowOptions {
        titlebar: None,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        kind: os::kind(),
        window_background: WindowBackgroundAppearance::Transparent,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(left, top), size(px(canvas.width), px(canvas.height))))),
        display_id: display.map(|display| display.id()),
        app_id: Some("dev.satcom.ain".into()),
        // Never the one in focus, yet always the one moving: GPUI holds a window that isn't active to about
        // 30 frames a second, which is what made these animations look choppy. The system's own low-power
        // and thermal limits stay.
        inactive_frame_interval: None,
        ..Default::default()
    }
}

impl Native {
    /// Takes over the freshly opened window, which belongs on the screen at `place`.
    pub fn attach(window: &mut Window, canvas: Size, place: Option<Place>) -> Self {
        let region: Region = Arc::new(Mutex::new(Size { width: 0.0, height: 0.0 }));
        let (rule, extra) = (Rule::default(), Extra::default());
        let pointer = os::attach(window, place, Arc::clone(&region), Arc::clone(&rule), Arc::clone(&extra));
        Self {
            region,
            extra,
            canvas,
            rule,
            hidden: Cell::new(false),
            unshaped: Cell::new(false),
            pointer,
            watches_hover: os::WATCHES_HOVER,
        }
    }

    /// Moves the window to the top center of the screen at `place`: another one was picked, or
    /// the screens changed. Where only the compositor places windows, it stays until the app starts
    /// again. `false` when the window couldn't be moved yet: ask again at the next frame.
    pub fn relocate(&self, window: &mut Window, place: Option<Place>) -> bool {
        os::relocate(window, place)
    }

    /// The Hidden style shows the pill or tucks it away: tucked away, it takes no click.
    pub fn set_hidden(&self, window: &mut Window, hidden: bool) {
        if self.hidden.replace(hidden) != hidden {
            self.take_input(window);
        }
    }

    /// The window's size.
    pub fn canvas(&self) -> Size {
        self.canvas
    }

    /// Hides the pill until the cursor rests on its spot, as `rule` says; `None` keeps it shown.
    /// Only where the platform can watch the cursor: elsewhere nothing hides.
    pub fn set_auto_hide(&self, rule: Option<AutoHide>) {
        *self.rule.lock().unwrap_or_else(|e| e.into_inner()) = rule;
    }

    /// From now on, `region` (centered at the top) is where the island takes the pointer.
    pub fn set_region(&self, window: &mut Window, region: Size) {
        {
            let mut current = self.region.lock().unwrap_or_else(|e| e.into_inner());
            if *current == region && !self.unshaped.get() {
                return;
            }
            *current = region;
        }
        self.take_input(window);
    }

    /// From now on, `areas` (from the window's top left) take the pointer too: the bubbles.
    pub fn set_extra(&self, window: &mut Window, areas: Vec<Bounds<Pixels>>) {
        {
            let mut current = self.extra.lock().unwrap_or_else(|e| e.into_inner());
            if *current == areas {
                return;
            }
            *current = areas;
        }
        self.take_input(window);
    }

    /// Tells the window which parts of it take the pointer: the pill's region, then the extra ones.
    fn take_input(&self, window: &mut Window) {
        let region = *self.region.lock().unwrap_or_else(|e| e.into_inner());
        let extra = self.extra.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let parts = if self.hidden.get() && !self.watches_hover { Vec::new() } else { input_parts(self.canvas, region, &extra) };
        window.set_input_region(Some(&parts));
        // Until it holds, the whole window takes the pointer: try again at the next frame.
        let shaped = os::shape(window, &parts);
        self.unshaped.set(!shaped);
        if !shaped {
            window.request_animation_frame();
        }
    }
}

/// The parts of a window `canvas` big that take the pointer: the pill's `region`, centered at the
/// top, and the `extra` areas, each with the input margin around it.
fn input_parts(canvas: Size, region: Size, extra: &[Bounds<Pixels>]) -> Vec<Bounds<Pixels>> {
    let within = (f64::from(canvas.width), f64::from(canvas.height));
    let part = |(x, y, width, height): (i32, i32, i32, i32)| {
        Bounds::new(point(px(x as f32), px(y as f32)), size(px(width as f32), px(height as f32)))
    };
    let pill = (region.width > 0.0).then(|| part(input_rect(within, (f64::from(region.width), f64::from(region.height)))));
    let more = extra.iter().filter_map(|area| {
        let area = Area {
            x: f64::from(f32::from(area.origin.x)),
            y: f64::from(f32::from(area.origin.y)),
            width: f64::from(f32::from(area.size.width)),
            height: f64::from(f32::from(area.size.height)),
        };
        area_rect(within, area).map(part)
    });
    pill.into_iter().chain(more).collect()
}

/// Makes `regions` the only parts of `window` that take the pointer, where the windowing system
/// can: what any see-through window of the app needs, the corner toasts' too. `false` when the
/// window couldn't be told yet: it still takes the pointer everywhere, so tell it again.
#[cfg(target_os = "linux")]
pub fn take_input(window: &mut Window, regions: &[Bounds<Pixels>]) -> bool {
    window.set_input_region(Some(regions));
    os::shape(window, regions)
}

/// How far below its screen's top an X11 window must start to clear the desktop's top panel, in
/// the screen's own pixels (see `os::top_inset`).
#[cfg(target_os = "linux")]
pub fn top_inset(screen_width: Option<f32>) -> f32 {
    os::top_inset(screen_width)
}

/// Whether windows are placed by the app (X11, or XWayland on GNOME) rather than by a Wayland compositor.
#[cfg(target_os = "linux")]
pub fn x11() -> bool {
    os::x11()
}

/// Lets clicks through another see-through window of the app (the corner toasts') everywhere but
/// on `parts`, and says which of them the cursor is over: a click-through window hears nothing of
/// the pointer itself. The window never takes the focus, so a click on it can't steal what the
/// user is typing.
#[cfg(windows)]
pub fn watch_parts(window: &mut Window, parts: Extra) -> Option<async_channel::Receiver<Option<usize>>> {
    os::watch_parts(window, parts)
}

#[cfg(windows)]
mod os {
    use std::time::Duration;

    use gpui_kit::{Bounds, Pixels, Window, WindowKind};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::{
            Dwm::{DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DwmSetWindowAttribute},
            Gdi::{ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        },
        System::LibraryLoader::{GetModuleHandleA, GetProcAddress},
        UI::HiDpi::GetDpiForWindow,
        UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, GetWindowRect, IsWindow, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
            SetWindowLongPtrW, SetWindowPos, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
        },
    };

    use super::{Extra, INPUT_MARGIN, Pointer, Region, Rule};
    use crate::{geometry::Size, island::reveal::Reveal, screens::Place};

    /// The cursor is watched: the window hears nothing of the pointer while clicks go through it.
    pub const WATCHES_HOVER: bool = true;

    /// Above every window, without a taskbar button.
    pub fn kind() -> WindowKind {
        WindowKind::PopUp
    }

    /// Nothing to shape: the cursor is watched instead (see `attach`).
    pub fn shape(_: &mut Window, _: &[Bounds<Pixels>]) -> bool {
        true
    }

    /// Flush with the screen's top edge: the island sits above the taskbar's world.
    pub fn top_inset(_: Option<f32>) -> f32 {
        0.0
    }

    const POLL: Duration = Duration::from_millis(16);
    /// Extra pixels around the pill that still count as inside, so leaving it is seen before the
    /// window turns click-through.
    const MARGIN: f32 = INPUT_MARGIN as f32;

    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        gradient: u32,
        animation: u32,
    }

    #[repr(C)]
    struct CompositionAttribute {
        attribute: u32,
        data: *mut AccentPolicy,
        size: usize,
    }

    /// WCA_ACCENT_POLICY.
    const ACCENT_POLICY: u32 = 0x13;

    /// Removes what Windows adds to a transparent window: the tint behind it and its shadow.
    fn bare(hwnd: HWND) {
        let policy = DWMNCRP_DISABLED;
        // SAFETY: `hwnd` is this process's live window, and `policy` outlives the call that reads it.
        let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, (&raw const policy).cast(), size_of_val(&policy) as u32) };
        // SAFETY: user32 is loaded in every GUI process; SetWindowCompositionAttribute has had this
        // signature since Windows 10, and is given a struct that lives through the call.
        unsafe {
            let Ok(user32) = GetModuleHandleA(windows::core::s!("user32.dll")) else { return };
            let Some(set) = GetProcAddress(user32, windows::core::s!("SetWindowCompositionAttribute")) else { return };
            let set: unsafe extern "system" fn(HWND, *mut CompositionAttribute) -> i32 = std::mem::transmute(set);
            let mut accent = AccentPolicy { state: 0, flags: 0, gradient: 0, animation: 0 };
            set(hwnd, &mut CompositionAttribute { attribute: ACCENT_POLICY, data: &mut accent, size: size_of::<AccentPolicy>() });
        }
    }

    /// Physical pixels per logical pixel on the window's screen.
    fn scale_of(hwnd: HWND) -> f32 {
        // SAFETY: only reads the DPI of this process's window.
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
    }

    /// Puts the window flush with the top edge of the screen at `place` (the one it is on when
    /// none is given), centered: where the window was asked to open is off by the frame Windows
    /// gives even an undecorated window.
    fn top_center(hwnd: HWND, place: Option<Place>) {
        let (mut rect, mut monitor) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
        // Twice: landing on a screen with another scale resizes the window once it is there.
        for _ in 0..2 {
            // SAFETY: the calls read this process's window and its monitor into the locals they are given.
            unsafe {
                if GetWindowRect(hwnd, &mut rect).is_err()
                    || !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut monitor).as_bool()
                {
                    return;
                }
                let width = rect.right - rect.left;
                let (screen_left, screen_top, screen_width) = match place {
                    Some(place) => (place.bounds.0, place.bounds.1, place.bounds.2 as i32),
                    None => (monitor.rcMonitor.left, monitor.rcMonitor.top, monitor.rcMonitor.right - monitor.rcMonitor.left),
                };
                let left = screen_left + (screen_width - width) / 2;
                let top = screen_top + (super::lowered() * scale_of(hwnd)).round() as i32;
                let _ = SetWindowPos(hwnd, None, left, top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }

    pub fn relocate(window: &mut Window, place: Option<Place>) -> bool {
        let Ok(handle) = HasWindowHandle::window_handle(window) else { return true };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else { return true };
        top_center(HWND(raw.hwnd.get() as *mut _), place);
        true
    }

    /// Whether the cursor is over the region (plus its margin) of the window at `hwnd`; `None`
    /// once the window is gone.
    fn inside(hwnd: HWND, region: Size) -> Option<bool> {
        let (mut cursor, mut rect) = (POINT::default(), RECT::default());
        // SAFETY: the calls only read the window's state and write to the locals they are given.
        unsafe {
            if !IsWindow(Some(hwnd)).as_bool() {
                return None;
            }
            if GetCursorPos(&mut cursor).is_err() || GetWindowRect(hwnd, &mut rect).is_err() {
                return Some(false);
            }
        }
        let scale = scale_of(hwnd);
        let (width, height) = ((region.width + 2.0 * MARGIN) * scale, (region.height + MARGIN) * scale);
        let left = rect.left as f32 + ((rect.right - rect.left) as f32 - width) / 2.0;
        let (x, y) = (cursor.x as f32, cursor.y as f32);
        Some(region.width > 0.0 && x >= left && x < left + width && y >= rect.top as f32 && y < rect.top as f32 + height)
    }

    /// Which of `areas` (logical pixels from the window's top left, each with the pill's margin
    /// around it) the cursor is over, if any.
    fn card_under(hwnd: HWND, areas: &[Bounds<Pixels>]) -> Option<usize> {
        if areas.is_empty() {
            return None;
        }
        let (mut cursor, mut origin) = (POINT::default(), POINT::default());
        // SAFETY: the calls only read the cursor and the window's place into the locals they are given.
        unsafe {
            if GetCursorPos(&mut cursor).is_err() || !ClientToScreen(hwnd, &mut origin).as_bool() {
                return None;
            }
        }
        let scale = scale_of(hwnd);
        let (x, y) = ((cursor.x - origin.x) as f32 / scale, (cursor.y - origin.y) as f32 / scale);
        areas.iter().position(|area| {
            let (left, top) = (f32::from(area.origin.x) - MARGIN, f32::from(area.origin.y) - MARGIN);
            let (right, bottom) = (left + f32::from(area.size.width) + 2.0 * MARGIN, top + f32::from(area.size.height) + 2.0 * MARGIN);
            x >= left && x < right && y >= top && y < bottom
        })
    }

    fn set_click_through(hwnd: HWND, through: bool) {
        let bits = (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0) as isize;
        // SAFETY: reads and rewrites the extended style of this process's own window.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if through { style | bits } else { style & !bits });
        }
    }

    /// With no part to watch, the cursor is looked up less often.
    const IDLE: Duration = Duration::from_millis(200);

    pub fn watch_parts(window: &mut Window, parts: Extra) -> Option<async_channel::Receiver<Option<usize>>> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Win32(raw) = handle.as_raw() else { return None };
        let hwnd = raw.hwnd.get();
        // SAFETY: reads and rewrites the extended style of this process's own window.
        unsafe {
            let window = HWND(hwnd as *mut _);
            SetWindowLongPtrW(window, GWL_EXSTYLE, GetWindowLongPtrW(window, GWL_EXSTYLE) | WS_EX_NOACTIVATE.0 as isize);
        }
        let (events, pointer) = async_channel::unbounded();
        let spawned = std::thread::Builder::new().name("toasts-pointer".into()).spawn(move || {
            let hwnd = HWND(hwnd as *mut _);
            let (mut over, mut through) = (None, None);
            loop {
                let watched = parts.lock().unwrap_or_else(|e| e.into_inner()).clone();
                std::thread::sleep(if watched.is_empty() { IDLE } else { POLL });
                // SAFETY: only asks whether this process's window still exists.
                if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                    return;
                }
                let now = card_under(hwnd, &watched);
                if through != Some(now.is_none()) {
                    through = Some(now.is_none());
                    set_click_through(hwnd, now.is_none());
                }
                if over != now {
                    over = now;
                    if events.send_blocking(now).is_err() {
                        return;
                    }
                }
            }
        });
        spawned.ok().map(|_| pointer)
    }

    pub fn attach(
        window: &mut Window,
        place: Option<Place>,
        region: Region,
        rule: Rule,
        extra: Extra,
    ) -> Option<async_channel::Receiver<Pointer>> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Win32(raw) = handle.as_raw() else { return None };
        let hwnd = raw.hwnd.get();
        bare(HWND(hwnd as *mut _));
        top_center(HWND(hwnd as *mut _), place);
        let (events, pointer) = async_channel::unbounded();
        // A click-through window gets no pointer events: watch the cursor instead, and say when
        // it enters or leaves the pill. A hidden pill lets every click through.
        let spawned = std::thread::Builder::new().name("island-pointer".into()).spawn(move || {
            let hwnd = HWND(hwnd as *mut _);
            let (mut over, mut reveal) = (None, Reveal::default());
            let (mut card, mut through) = (None, None);
            loop {
                std::thread::sleep(POLL);
                let region = *region.lock().unwrap_or_else(|e| e.into_inner());
                let rule = *rule.lock().unwrap_or_else(|e| e.into_inner());
                let Some(on_spot) = inside(hwnd, region) else { return };
                let next = reveal.step(rule, on_spot, std::time::Instant::now());
                if next.shown != reveal.shown && events.send_blocking(Pointer::Shown(next.shown)).is_err() {
                    return;
                }
                reveal = next;
                let now = on_spot && reveal.shown;
                // A bubble takes clicks too, without opening the island.
                let on_card = card_under(hwnd, &extra.lock().unwrap_or_else(|e| e.into_inner()));
                let pass = !(now || on_card.is_some());
                if through != Some(pass) {
                    through = Some(pass);
                    set_click_through(hwnd, pass);
                }
                if over != Some(now) {
                    over = Some(now);
                    if events.send_blocking(Pointer::Over(now)).is_err() {
                        return;
                    }
                }
                if card != on_card {
                    card = on_card;
                    if events.send_blocking(Pointer::Card(on_card)).is_err() {
                        return;
                    }
                }
            }
        });
        spawned.ok().map(|_| pointer)
    }
}

#[cfg(target_os = "linux")]
mod os {
    use std::{
        cell::RefCell,
        sync::atomic::{AtomicBool, Ordering},
    };

    use gpui_kit::{
        Bounds, Pixels, Window, WindowKind,
        layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    };
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::{
        connection::Connection,
        protocol::{
            shape::{ConnectionExt as _, SK, SO},
            xproto::{AtomEnum, ClipOrdering, ConfigureWindowAux, ConnectionExt as _, Rectangle},
        },
        rust_connection::RustConnection,
    };

    use super::{Extra, INPUT_MARGIN, Pointer, Region, Rule};
    use crate::{island::reveal::Reveal, screens::Place};

    /// The window's input region does that work: the view's own hover events say where the pointer is.
    pub const WATCHES_HOVER: bool = false;

    /// Set once the app was told to use X11 (see `windowing`), or runs in an X11 session.
    pub static X11: AtomicBool = AtomicBool::new(false);

    pub fn x11() -> bool {
        X11.load(Ordering::Relaxed) || std::env::var_os("WAYLAND_DISPLAY").is_none_or(|display| display.is_empty())
    }

    /// On Wayland only the compositor can put a window at the top of the screen, above the rest:
    /// through layer-shell. On X11 an unmanaged window does it by itself.
    pub fn kind() -> WindowKind {
        if x11() {
            return WindowKind::PopUp;
        }
        WindowKind::LayerShell(LayerShellOptions {
            namespace: "ain".into(),
            layer: Layer::Overlay,
            anchor: Anchor::TOP,
            // Flush with the screen's edge, over any panel's reserved strip.
            exclusive_zone: Some(gpui_kit::px(-1.0)),
            exclusive_edge: None,
            margin: None,
            keyboard_interactivity: KeyboardInteractivity::None,
        })
    }

    /// The X11 window behind `window`, if it is one.
    fn x11_window(window: &Window) -> Option<u32> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
            RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
            _ => None,
        }
    }

    thread_local! {
        /// The connection the input shape is set through: it is set again at every frame the island
        /// moves, and opening a connection to the X server each time is most of what a frame costs.
        static SHAPING: RefCell<Option<RustConnection>> = const { RefCell::new(None) };
    }

    /// Runs `ask` on the shaping connection, made the first time and again after one that failed.
    fn shaping<T>(ask: impl FnOnce(&RustConnection) -> Result<T, String>) -> Result<T, String> {
        SHAPING.with(|slot| {
            let mut slot = slot.borrow_mut();
            let connection = match slot.take() {
                Some(connection) => connection,
                None => RustConnection::connect(None).map_err(|e| e.to_string())?.0,
            };
            let answer = ask(&connection);
            // A connection that failed is not kept.
            if answer.is_ok() {
                *slot = Some(connection);
            }
            answer
        })
    }

    /// Makes `regions` the only parts of an X11 window that take the pointer (its input shape).
    /// A Wayland surface's input region was already set through GPUI. `false` when the X server
    /// refused (it says why once): the window then takes the pointer everywhere, as before.
    pub fn shape(window: &mut Window, regions: &[Bounds<Pixels>]) -> bool {
        let Some(id) = x11_window(window) else { return true };
        let scale = window.scale_factor();
        let physical = |pixels: Pixels| (f32::from(pixels) * scale).round();
        let rectangles: Vec<Rectangle> = regions
            .iter()
            .map(|region| Rectangle {
                x: physical(region.origin.x) as i16,
                y: physical(region.origin.y) as i16,
                width: physical(region.size.width) as u16,
                height: physical(region.size.height) as u16,
            })
            .collect();
        // Checked, which waits for the server's answer: a request it refuses would otherwise fail unseen.
        let shaped = shaping(|connection| {
            let asked = connection.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, id, 0, 0, &rectangles);
            asked.map_err(|e| e.to_string())?.check().map_err(|e| e.to_string())
        });
        if let Err(e) = &shaped {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                eprintln!("ain: could not shape a window's input: {e}");
            }
        }
        shaped.is_ok()
    }

    /// Where the desktop's usable area starts, in pixels from the screen's top: under a top panel
    /// (GNOME's bar), which an unmanaged X11 window would otherwise cover.
    fn panel_height(connection: &RustConnection, root: u32) -> Option<i32> {
        let atom = connection.intern_atom(false, b"_NET_WORKAREA").ok()?.reply().ok()?.atom;
        let area = connection.get_property(false, root, atom, AtomEnum::CARDINAL, 0, 4).ok()?.reply().ok()?;
        // The work area of the first desktop: x, y, width, height.
        let top = area.value32()?.nth(1)?;
        i32::try_from(top).ok().filter(|top| *top > 0)
    }

    /// How far down an X11 island opens, in the screen's own (logical) pixels: below the desktop's
    /// top panel, if there is one. `screen_width` is the screen's width in those pixels, which
    /// tells them from the physical ones X11 counts in. A layer-shell surface needs none of this:
    /// the compositor places it.
    pub fn top_inset(screen_width: Option<f32>) -> f32 {
        if !x11() {
            return 0.0;
        }
        let inset = || {
            let (connection, screen) = RustConnection::connect(None).ok()?;
            let root = connection.setup().roots.get(screen)?;
            let top = panel_height(&connection, root.root)? as f32;
            let scale = screen_width.filter(|width| *width > 0.0).map_or(1.0, |width| f32::from(root.width_in_pixels) / width);
            Some(top / scale.max(0.1))
        };
        inset().unwrap_or(0.0)
    }

    /// Moves an X11 window to the top center of the screen at `place`, under the desktop's top
    /// panel. A layer-shell surface stays where the compositor put it. `false` when the X server
    /// didn't move it.
    pub fn relocate(window: &mut Window, place: Option<Place>) -> bool {
        let (Some(id), Some(place)) = (x11_window(window), place) else { return true };
        let lowered = (super::lowered() * window.scale_factor()).round() as i32;
        let moved = || {
            let (connection, screen) = RustConnection::connect(None).ok()?;
            let root = connection.setup().roots.get(screen)?.root;
            let width = i32::from(connection.get_geometry(id).ok()?.reply().ok()?.width);
            let top = place.bounds.1 + panel_height(&connection, root).unwrap_or(0) + lowered;
            let to = ConfigureWindowAux::new().x(place.bounds.0 + (place.bounds.2 as i32 - width) / 2).y(top);
            connection.configure_window(id, &to).ok()?.check().ok()
        };
        let moved = moved().is_some();
        if !moved {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                eprintln!("ain: could not move the island to its screen");
            }
        }
        moved
    }

    const POLL: std::time::Duration = std::time::Duration::from_millis(16);
    /// Without the Hidden style there is nothing to watch for: the rule is looked up less often.
    const IDLE: std::time::Duration = std::time::Duration::from_millis(250);

    /// Whether the pointer is on the pill's spot: `region` (logical pixels, with the input
    /// margin), centered at the top of the window `id`.
    fn on_spot(connection: &RustConnection, root: u32, id: u32, region: crate::geometry::Size, scale: f32) -> Option<bool> {
        let pointer = connection.query_pointer(root).ok()?.reply().ok()?;
        let origin = connection.translate_coordinates(id, root, 0, 0).ok()?.reply().ok()?;
        let window = f32::from(connection.get_geometry(id).ok()?.reply().ok()?.width);
        let margin = INPUT_MARGIN as f32;
        let (width, height) = ((region.width + 2.0 * margin) * scale, (region.height + margin) * scale);
        let (left, top) = (f32::from(origin.dst_x) + (window - width) / 2.0, f32::from(origin.dst_y));
        let (x, y) = (f32::from(pointer.root_x), f32::from(pointer.root_y));
        Some(region.width > 0.0 && x >= left && x < left + width && y >= top && y < top + height)
    }

    /// The window's input region says where the pointer is, but not while the Hidden style keeps
    /// the pill out of sight: in an X11 session the cursor is watched for that. Under a Wayland
    /// compositor (XWayland included) no app can see the cursor, and nothing hides.
    pub fn attach(window: &mut Window, _: Option<Place>, region: Region, rule: Rule, _: Extra) -> Option<async_channel::Receiver<Pointer>> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|display| !display.is_empty()) {
            return None;
        }
        let (id, scale) = (x11_window(window)?, window.scale_factor());
        let (connection, screen) = RustConnection::connect(None).ok()?;
        let root = connection.setup().roots.get(screen)?.root;
        let (events, pointer) = async_channel::unbounded();
        let spawned = std::thread::Builder::new().name("island-pointer".into()).spawn(move || {
            let mut reveal = Reveal::default();
            loop {
                let rule = *rule.lock().unwrap_or_else(|e| e.into_inner());
                std::thread::sleep(if rule.is_some() || !reveal.shown { POLL } else { IDLE });
                let region = *region.lock().unwrap_or_else(|e| e.into_inner());
                let inside = if rule.is_some() { on_spot(&connection, root, id, region, scale) } else { Some(false) };
                let Some(inside) = inside else { return };
                let next = reveal.step(rule, inside, std::time::Instant::now());
                if next.shown != reveal.shown && events.send_blocking(Pointer::Shown(next.shown)).is_err() {
                    return;
                }
                reveal = next;
            }
        });
        spawned.ok().map(|_| pointer)
    }
}
