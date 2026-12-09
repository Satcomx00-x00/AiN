//! The island's window, per platform: one transparent, undecorated window on top of everything,
//! at the top center of the screen, that never takes focus and never moves or resizes. Only the
//! part where the pill is drawn takes the pointer; the rest lets clicks through.

use std::sync::{Arc, Mutex};

use gpui_kit::{App, Bounds, Pixels, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, point, px, size};

use crate::geometry::Size;

/// The part of the window that takes the pointer: `size`, centered at the window's top.
type Region = Arc<Mutex<Size>>;

pub struct Native {
    region: Region,
    canvas: Size,
    /// Whether the pointer is over the region, where the platform tells us itself; elsewhere the
    /// view's own hover events say so.
    pub hover: Option<async_channel::Receiver<bool>>,
}

/// For trying a build beside an installed AiN: how much lower on the screen the island sits, in pixels.
fn lowered() -> f32 {
    std::env::var("AIN_ISLAND_TOP").ok().and_then(|top| top.parse().ok()).unwrap_or(0.0)
}

/// The options of a window `canvas` big, at the top center of the main screen.
pub fn options(cx: &App, canvas: Size) -> WindowOptions {
    let screen = cx.primary_display().map(|display| display.bounds());
    let left = screen.map_or(px(0.0), |screen| screen.origin.x + (screen.size.width - px(canvas.width)) / 2.0);
    let top = screen.map_or(px(0.0), |screen| screen.origin.y) + px(lowered());
    WindowOptions {
        titlebar: None,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        kind: WindowKind::PopUp,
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
        let hover = os::attach(window, canvas, Arc::clone(&region));
        Self { region, canvas, hover }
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
    }
}

#[cfg(windows)]
mod os {
    use std::time::Duration;

    use gpui_kit::Window;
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

    use super::Region;
    use crate::geometry::Size;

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

    pub fn attach(window: &mut Window, _: Size, region: Region) -> Option<async_channel::Receiver<bool>> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Win32(raw) = handle.as_raw() else { return None };
        let hwnd = raw.hwnd.get();
        bare(HWND(hwnd as *mut _));
        top_center(HWND(hwnd as *mut _));
        let (hovered, hover) = async_channel::unbounded();
        // A click-through window gets no pointer events: watch the cursor instead, and say when
        // it enters or leaves the pill.
        let spawned = std::thread::Builder::new().name("island-pointer".into()).spawn(move || {
            let hwnd = HWND(hwnd as *mut _);
            let mut over = None;
            loop {
                std::thread::sleep(POLL);
                let region = *region.lock().unwrap_or_else(|e| e.into_inner());
                let Some(now) = inside(hwnd, region) else { return };
                if over != Some(now) {
                    over = Some(now);
                    set_click_through(hwnd, !now);
                    if hovered.send_blocking(now).is_err() {
                        return;
                    }
                }
            }
        });
        spawned.ok().map(|_| hover)
    }
}

#[cfg(not(windows))]
mod os {
    use gpui_kit::Window;

    use super::Region;
    use crate::geometry::Size;

    /// The window's input region does the work: nothing to watch.
    pub fn attach(_: &mut Window, _: Size, _: Region) -> Option<async_channel::Receiver<bool>> {
        None
    }
}
