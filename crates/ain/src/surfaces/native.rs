//! What the popup and the capture overlay need from the system that GPUI has no call for: where
//! the pointer is on the desktop, hiding a window without closing it, and putting a window
//! exactly where it belongs.

use std::rc::Rc;

use gpui_kit::{App, Bounds, Pixels, PlatformDisplay, Window, point, px, size};

/// The popup sits this far down its screen, like a launcher.
const TOP: f32 = 0.22;

/// Where a launcher `width` wide goes on a screen (`x`, `y`, `width`, `height`): centered, a
/// little above the middle. In whatever unit the screen is given in.
pub fn launcher_origin(screen: (f32, f32, f32, f32), width: f32) -> (f32, f32) {
    (screen.0 + (screen.2 - width) / 2.0, screen.1 + screen.3 * TOP)
}

/// Where the pointer is on the desktop, in the capture's pixels. Where the system doesn't say,
/// the middle of the screen the pill sits on.
pub fn pointer(cx: &App) -> (i32, i32) {
    os::pointer().unwrap_or_else(|| {
        let center = crate::screens::display(cx).map(|display| display.bounds().center()).unwrap_or_default();
        (f32::from(center.x) as i32, f32::from(center.y) as i32)
    })
}

/// Where to open the popup, `width`×`height` big: on the screen under the pointer where the
/// system tells which one that is, else on the screen the pill sits on.
pub fn popup_bounds(cx: &App, width: f32, height: f32) -> Bounds<Pixels> {
    let screen = os::screen_under_pointer().or_else(|| {
        let display = crate::screens::display(cx)?;
        let screen = crate::screens::area(cx, display.bounds());
        Some((f32::from(screen.origin.x), f32::from(screen.origin.y), f32::from(screen.size.width), f32::from(screen.size.height)))
    });
    let (left, top) = screen.map_or((0.0, 0.0), |screen| launcher_origin(screen, width));
    Bounds::new(point(px(left), px(top)), size(px(width), px(height)))
}

/// The screen under the pointer, where the system says which one that is; else the one the pill
/// sits on, else the main one.
pub fn display_under_pointer(cx: &App) -> Option<Rc<dyn PlatformDisplay>> {
    let near = |logical: f32, wanted: f32| (logical - wanted).abs() <= 1.0;
    let under = os::screen_under_pointer().and_then(|(x, y, width, height)| {
        cx.displays().into_iter().find(|display| {
            let bounds = display.bounds();
            near(f32::from(bounds.origin.x), x)
                && near(f32::from(bounds.origin.y), y)
                && near(f32::from(bounds.size.width), width)
                && near(f32::from(bounds.size.height), height)
        })
    });
    under.or_else(|| crate::screens::display(cx)).or_else(|| cx.primary_display())
}

/// Makes `window` cover exactly the screen it was opened on, whose area is `screen` as GPUI counts
/// it: the system gives even an undecorated window a frame of its own, and puts it a little off.
pub fn cover_screen(window: &mut Window, screen: Bounds<Pixels>) {
    let scale = window.scale_factor();
    let physical = |length: Pixels| (f32::from(length) * scale).round();
    let origin = (physical(screen.origin.x) as i32, physical(screen.origin.y) as i32);
    let size = (physical(screen.size.width) as u32, physical(screen.size.height) as u32);
    os::cover(window, origin, size);
}

#[cfg(windows)]
pub use os::cover_later;
pub use os::{bare, cover, focus, hide, place_popup, reveal};

#[cfg(windows)]
mod os {
    use gpui_kit::{App, Window};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::{
            Dwm::{DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DwmSetWindowAttribute},
            Gdi::{ClientToScreen, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
        },
        System::LibraryLoader::{GetModuleHandleA, GetProcAddress},
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::{
                GetClientRect, GetCursorPos, GetWindowRect, IsWindow, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
                SetWindowPos, ShowWindow,
            },
        },
    };

    use super::launcher_origin;

    fn hwnd_of(window: &Window) -> Option<HWND> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Win32(raw) = handle.as_raw() else { return None };
        Some(HWND(raw.hwnd.get() as *mut _))
    }

    /// The pointer's place on the desktop, in physical pixels.
    pub fn pointer() -> Option<(i32, i32)> {
        let mut cursor = POINT::default();
        // SAFETY: the call only writes to the local it is given.
        unsafe { GetCursorPos(&mut cursor) }.ok()?;
        Some((cursor.x, cursor.y))
    }

    /// The monitor under the pointer: its rectangle in physical pixels, and how many of them
    /// make one logical pixel there.
    fn monitor_under_pointer() -> Option<(RECT, f32)> {
        let (x, y) = pointer()?;
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut dpi_y) = (0, 0);
        // SAFETY: the calls read the monitor nearest to a point into the locals they are given.
        let monitor: HMONITOR = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
        // SAFETY: as above.
        if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return None;
        }
        // SAFETY: as above.
        let known = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) }.is_ok();
        Some((info.rcMonitor, if known && dpi > 0 { dpi as f32 / 96.0 } else { 1.0 }))
    }

    /// The screen under the pointer, in logical pixels as GPUI counts them on Windows: physical
    /// ones divided by that screen's scale.
    pub fn screen_under_pointer() -> Option<(f32, f32, f32, f32)> {
        let (screen, scale) = monitor_under_pointer()?;
        let logical = |physical: i32| physical as f32 / scale;
        Some((logical(screen.left), logical(screen.top), logical(screen.right - screen.left), logical(screen.bottom - screen.top)))
    }

    /// Moves the window so that what it draws starts exactly at (`x`, `y`) of the desktop, and
    /// with `size` is exactly that big: Windows gives even an undecorated window a frame, so
    /// the window itself starts a little before what it shows.
    fn place_content(hwnd: HWND, x: i32, y: i32, size: Option<(i32, i32)>) {
        let (mut outer, mut inner, mut corner) = (RECT::default(), RECT::default(), POINT::default());
        // SAFETY: the calls read this process's window into the locals they are given, then move it.
        unsafe {
            if GetWindowRect(hwnd, &mut outer).is_err()
                || GetClientRect(hwnd, &mut inner).is_err()
                || !ClientToScreen(hwnd, &mut corner).as_bool()
            {
                return;
            }
            let (left, top) = (x - (corner.x - outer.left), y - (corner.y - outer.top));
            let _ = match size {
                Some((width, height)) => {
                    let (frame_x, frame_y) = (outer.right - outer.left - inner.right, outer.bottom - outer.top - inner.bottom);
                    SetWindowPos(hwnd, None, left, top, width + frame_x, height + frame_y, SWP_NOZORDER | SWP_NOACTIVATE)
                }
                None => SetWindowPos(hwnd, None, left, top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE),
            };
        }
    }

    /// Puts the popup, `width`×`height` logical pixels big, where a launcher goes on the screen
    /// under the pointer. Its size is set too: GPUI only opens a window where it was asked to
    /// on the main screen, and gives it a size of its own choosing on the others.
    pub fn place_popup(window: &mut Window, width: f32, height: f32) {
        let (Some(hwnd), Some((screen, scale))) = (hwnd_of(window), monitor_under_pointer()) else { return };
        let physical = (screen.left as f32, screen.top as f32, (screen.right - screen.left) as f32, (screen.bottom - screen.top) as f32);
        let (left, top) = launcher_origin(physical, width * scale);
        let size = Some(((width * scale).round() as i32, (height * scale).round() as i32));
        // Twice: landing on a screen with another scale resizes the window once it is there.
        for _ in 0..2 {
            place_content(hwnd, left.round() as i32, top.round() as i32, size);
        }
    }

    /// Makes the window cover exactly the screen at `origin`, `size` big, in physical pixels.
    pub fn cover(window: &mut Window, origin: (i32, i32), size: (u32, u32)) {
        let Some(hwnd) = hwnd_of(window) else { return };
        place_content(hwnd, origin.0, origin.1, Some((size.0 as i32, size.1 as i32)));
    }

    /// As `cover`, for a window that is already drawing, once what runs now is done; then shows
    /// it again if it was hidden (`reveal`). Resizing a window calls back into it at once, and
    /// GPUI drops that call while the app is busy (as it is whenever a window is at hand): the
    /// window would go on drawing at its old size, clipped. Later, the app is free to hear it.
    pub fn cover_later(window: &Window, cx: &mut App, origin: (i32, i32), size: (u32, u32), reveal: bool) {
        let Some(hwnd) = hwnd_of(window) else { return };
        // A window handle is not `Send`; its address is.
        let address = hwnd.0 as isize;
        cx.spawn(async move |_| {
            let hwnd = HWND(address as *mut _);
            // SAFETY: only asks whether the window still exists.
            if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                return;
            }
            // Twice: landing on a screen with another scale resizes the window once it is there.
            for _ in 0..2 {
                place_content(hwnd, origin.0, origin.1, Some((size.0 as i32, size.1 as i32)));
            }
            if reveal {
                // SAFETY: shows this process's own window.
                let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
            }
        })
        .detach();
    }

    /// Takes the window off the screen without closing it. `false` when it couldn't.
    pub fn hide(window: &mut Window) -> bool {
        let Some(hwnd) = hwnd_of(window) else { return false };
        // SAFETY: hides this process's own window.
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        true
    }

    /// Puts a hidden window back on the screen; activating it is GPUI's part.
    pub fn reveal(window: &mut Window) {
        let Some(hwnd) = hwnd_of(window) else { return };
        // SAFETY: shows this process's own window.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    }

    /// Activating the window (GPUI's `activate_window`) gives it the keyboard.
    pub fn focus(_: &mut Window) {}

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
    /// The same as the island does for its own window (`island/native.rs`).
    pub fn bare(window: &mut Window) {
        let Some(hwnd) = hwnd_of(window) else { return };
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
}

/// On X11 (GNOME runs the app through XWayland) a window is put where it belongs through the X
/// server; a Wayland window opens where the compositor puts it. Either way it is closed rather
/// than hidden.
#[cfg(target_os = "linux")]
mod os {
    use gpui_kit::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::{
        protocol::xproto::{ConfigureWindowAux, ConnectionExt as _, InputFocus},
        rust_connection::RustConnection,
    };

    /// The X11 window behind `window`, if it is one.
    fn x11_window(window: &Window) -> Option<u32> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
            RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
            _ => None,
        }
    }

    pub fn pointer() -> Option<(i32, i32)> {
        None
    }

    pub fn screen_under_pointer() -> Option<(f32, f32, f32, f32)> {
        None
    }

    pub fn place_popup(_: &mut Window, _: f32, _: f32) {}

    /// Makes an X11 window cover exactly the area at `origin`, `size` big, in physical pixels.
    /// Where it was asked to open isn't enough: GPUI opens a window asked for at the desktop's
    /// very corner two pixels to its right (its fix for a GNOME bug), and gives it no other size
    /// later.
    pub fn cover(window: &mut Window, origin: (i32, i32), size: (u32, u32)) {
        let Some(id) = x11_window(window) else { return };
        let covered = RustConnection::connect(None).map_err(|e| e.to_string()).and_then(|(connection, _)| {
            let to = ConfigureWindowAux::new().x(origin.0).y(origin.1).width(size.0.max(1)).height(size.1.max(1));
            connection.configure_window(id, &to).map_err(|e| e.to_string())?.check().map_err(|e| e.to_string())
        });
        if let Err(e) = covered {
            eprintln!("ain: couldn't place a window: {e}");
        }
    }

    pub fn hide(_: &mut Window) -> bool {
        false
    }

    pub fn reveal(_: &mut Window) {}

    pub fn bare(_: &mut Window) {}

    /// Gives an X11 window the keyboard. Activating it (GPUI's `activate_window`) asks the window
    /// manager, which has no say over the app's popups: they are unmanaged, to sit above other
    /// windows, and such a window gets the keys only when it takes the focus itself. Without
    /// this, Escape and typing never reach a popup opened from a shortcut. A Wayland window is
    /// given the keyboard by its compositor.
    pub fn focus(window: &mut Window) {
        let Some(id) = x11_window(window) else { return };
        let focused = RustConnection::connect(None).map_err(|e| e.to_string()).and_then(|(connection, _)| {
            let asked = connection.set_input_focus(InputFocus::POINTER_ROOT, id, x11rb::CURRENT_TIME);
            asked.map_err(|e| e.to_string())?.check().map_err(|e| e.to_string())
        });
        if let Err(e) = focused {
            eprintln!("ain: couldn't give a window the keyboard: {e}");
        }
    }
}

/// Elsewhere GPUI's own placement has to do: a window opens where its options say, and is closed
/// rather than hidden.
#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    use gpui_kit::Window;

    pub fn pointer() -> Option<(i32, i32)> {
        None
    }

    pub fn screen_under_pointer() -> Option<(f32, f32, f32, f32)> {
        None
    }

    pub fn place_popup(_: &mut Window, _: f32, _: f32) {}

    pub fn cover(_: &mut Window, _: (i32, i32), _: (u32, u32)) {}

    pub fn hide(_: &mut Window) -> bool {
        false
    }

    pub fn reveal(_: &mut Window) {}

    pub fn bare(_: &mut Window) {}

    pub fn focus(_: &mut Window) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_popup_sits_centered_a_little_above_the_middle() {
        assert_eq!(launcher_origin((0.0, 0.0, 1920.0, 1000.0), 460.0), (730.0, 220.0));
        // On a second screen, to the left of the main one and higher.
        assert_eq!(launcher_origin((-2560.0, -200.0, 2560.0, 1000.0), 460.0), (-1510.0, 20.0));
    }
}
