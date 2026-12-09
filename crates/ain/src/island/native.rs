//! The island's window, per platform: one transparent, undecorated window on top of everything,
//! at the top center of the screen, that never takes focus and never moves or resizes. Only the
//! part where the pill is drawn takes the pointer; the rest lets clicks through.

use std::sync::{Arc, Mutex};

use gpui_kit::{App, Bounds, Pixels, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, point, px, size};

use super::reveal::AutoHide;
use crate::geometry::Size;

/// The part of the window that takes the pointer: `size`, centered at the window's top.
type Region = Arc<Mutex<Size>>;
/// The Hidden style's rule, when that style is chosen.
type Rule = Arc<Mutex<Option<AutoHide>>>;

/// What the platform tells about the pointer, where it watches it itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code, reason = "only Windows watches the cursor so far"))]
pub enum Pointer {
    /// It came over the pill (true) or left it (false).
    Over(bool),
    /// The auto-hide rule shows (true) or hides (false) the pill.
    Shown(bool),
}

pub struct Native {
    region: Region,
    canvas: Size,
    rule: Rule,
    /// Where the platform watches the pointer itself; elsewhere the view's own hover events say
    /// when it is over the pill, and the pill never hides.
    pub pointer: Option<async_channel::Receiver<Pointer>>,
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

/// The options of a window `canvas` big, at the top center of the main screen.
pub fn options(cx: &App, canvas: Size) -> WindowOptions {
    let screen = cx.primary_display().map(|display| display.bounds());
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
        app_id: Some("dev.satcom.ain".into()),
        ..Default::default()
    }
}

impl Native {
    /// Takes over the freshly opened window.
    pub fn attach(window: &mut Window, canvas: Size) -> Self {
        let region: Region = Arc::new(Mutex::new(Size { width: 0.0, height: 0.0 }));
        let rule = Rule::default();
        let pointer = os::attach(window, canvas, Arc::clone(&region), Arc::clone(&rule));
        Self { region, canvas, rule, pointer }
    }

    /// Hides the pill until the cursor rests on its spot, as `rule` says; `None` keeps it shown.
    /// Only where the platform can watch the cursor: elsewhere nothing hides.
    pub fn set_auto_hide(&self, rule: Option<AutoHide>) {
        *self.rule.lock().unwrap_or_else(|e| e.into_inner()) = rule;
    }

    /// From now on, `region` (centered at the top) is where the island takes the pointer.
    pub fn set_region(&self, window: &mut Window, region: Size) {
        let mut current = self.region.lock().unwrap_or_else(|e| e.into_inner());
        if *current == region {
            return;
        }
        *current = region;
        let left = (self.canvas.width - region.width) / 2.0;
        let bounds: Bounds<Pixels> = Bounds::new(point(px(left), px(0.0)), size(px(region.width), px(region.height)));
        window.set_input_region(Some(&[bounds]));
        os::shape(window, bounds);
    }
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
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        },
        System::LibraryLoader::{GetModuleHandleA, GetProcAddress},
        UI::HiDpi::GetDpiForWindow,
        UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, GetWindowRect, IsWindow, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
            SetWindowLongPtrW, SetWindowPos, WS_EX_LAYERED, WS_EX_TRANSPARENT,
        },
    };

    use super::{Pointer, Region, Rule};
    use crate::{geometry::Size, island::reveal::Reveal};

    /// Above every window, without a taskbar button.
    pub fn kind() -> WindowKind {
        WindowKind::PopUp
    }

    /// Nothing to shape: the cursor is watched instead (see `attach`).
    pub fn shape(_: &mut Window, _: Bounds<Pixels>) {}

    /// Flush with the screen's top edge: the island sits above the taskbar's world.
    pub fn top_inset(_: Option<f32>) -> f32 {
        0.0
    }

    const POLL: Duration = Duration::from_millis(16);
    /// Extra pixels around the pill that still count as inside, so leaving it is seen before the
    /// window turns click-through.
    const MARGIN: f32 = 6.0;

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

    /// Puts the window flush with its screen's top edge, centered: where the window was asked to
    /// open is off by the frame Windows gives even an undecorated window.
    fn top_center(hwnd: HWND) {
        let (mut rect, mut monitor) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
        // SAFETY: the calls read this process's window and its monitor into the locals they are given.
        unsafe {
            if GetWindowRect(hwnd, &mut rect).is_err()
                || !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut monitor).as_bool()
            {
                return;
            }
            let width = rect.right - rect.left;
            let screen = monitor.rcMonitor;
            let left = screen.left + (screen.right - screen.left - width) / 2;
            let top = screen.top + (super::lowered() * scale_of(hwnd)).round() as i32;
            let _ = SetWindowPos(hwnd, None, left, top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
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

    fn set_click_through(hwnd: HWND, through: bool) {
        let bits = (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0) as isize;
        // SAFETY: reads and rewrites the extended style of this process's own window.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if through { style | bits } else { style & !bits });
        }
    }

    pub fn attach(window: &mut Window, _: Size, region: Region, rule: Rule) -> Option<async_channel::Receiver<Pointer>> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Win32(raw) = handle.as_raw() else { return None };
        let hwnd = raw.hwnd.get();
        bare(HWND(hwnd as *mut _));
        top_center(HWND(hwnd as *mut _));
        let (events, pointer) = async_channel::unbounded();
        // A click-through window gets no pointer events: watch the cursor instead, and say when
        // it enters or leaves the pill. A hidden pill lets every click through.
        let spawned = std::thread::Builder::new().name("island-pointer".into()).spawn(move || {
            let hwnd = HWND(hwnd as *mut _);
            let (mut over, mut reveal) = (None, Reveal::default());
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
                if over != Some(now) {
                    over = Some(now);
                    set_click_through(hwnd, !now);
                    if events.send_blocking(Pointer::Over(now)).is_err() {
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
    use std::sync::atomic::{AtomicBool, Ordering};

    use gpui_kit::{
        Bounds, Pixels, Window, WindowKind,
        layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    };
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::{
        connection::Connection,
        protocol::{
            shape::{ConnectionExt as _, SK, SO},
            xproto::{AtomEnum, ClipOrdering, ConnectionExt as _, Rectangle},
        },
        rust_connection::RustConnection,
    };

    use super::{Pointer, Region, Rule};
    use crate::geometry::Size;

    /// Set once the app was told to use X11 (see `windowing`), or runs in an X11 session.
    pub static X11: AtomicBool = AtomicBool::new(false);

    fn x11() -> bool {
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

    /// Makes `region` the only part of an X11 window that takes the pointer (its input shape).
    /// A Wayland surface's input region was already set through GPUI.
    pub fn shape(window: &mut Window, region: Bounds<Pixels>) {
        let Some(id) = x11_window(window) else { return };
        let scale = window.scale_factor();
        let physical = |pixels: Pixels| (f32::from(pixels) * scale).round();
        let rectangle = Rectangle {
            x: physical(region.origin.x) as i16,
            y: physical(region.origin.y) as i16,
            width: physical(region.size.width) as u16,
            height: physical(region.size.height) as u16,
        };
        let shaped = RustConnection::connect(None).map_err(|e| e.to_string()).and_then(|(connection, _)| {
            connection.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, id, 0, 0, &[rectangle]).map_err(|e| e.to_string())?;
            connection.flush().map_err(|e| e.to_string())
        });
        if let Err(e) = shaped {
            eprintln!("ain: could not shape the island's input: {e}");
        }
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

    /// The window's input region does the work: nothing to watch.
    pub fn attach(_: &mut Window, _: Size, _: Region, _: Rule) -> Option<async_channel::Receiver<Pointer>> {
        None
    }
}

/// macOS, for now, has only what GPUI gives a pop-up window: it floats above other windows and
/// reports its own hover, but takes the pointer over its whole canvas.
#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    use gpui_kit::{Bounds, Pixels, Window, WindowKind};

    use super::{Pointer, Region, Rule};
    use crate::geometry::Size;

    pub fn kind() -> WindowKind {
        WindowKind::PopUp
    }

    pub fn shape(_: &mut Window, _: Bounds<Pixels>) {}

    pub fn top_inset(_: Option<f32>) -> f32 {
        0.0
    }

    pub fn attach(_: &mut Window, _: Size, _: Region, _: Rule) -> Option<async_channel::Receiver<Pointer>> {
        None
    }
}
