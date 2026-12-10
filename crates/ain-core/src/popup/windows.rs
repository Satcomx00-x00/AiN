//! Focus hand-off and a synthetic Ctrl+V, so a picked item lands where the user was typing.

use std::{thread, time::Duration};

use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow},
};

/// Time for focus to move back before typing into it.
const SETTLE: Duration = Duration::from_millis(80);

/// The focused window, unless it's one of ours.
pub fn foreground() -> Option<isize> {
    // SAFETY: a plain query with no arguments.
    let hwnd = unsafe { GetForegroundWindow() };
    let mut pid = 0u32;
    // SAFETY: `hwnd` is a window handle (or null, which the call rejects); `pid` is valid for the call.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (!hwnd.is_invalid() && pid != std::process::id()).then_some(hwnd.0 as isize)
}

pub fn paste_into(previous: Option<isize>) {
    if let Some(h) = previous {
        // SAFETY: `h` came from GetForegroundWindow; if that window is gone the call just fails.
        unsafe {
            let _ = SetForegroundWindow(HWND(h as *mut _));
        }
    }
    thread::sleep(SETTLE);
    crate::platform::windows::keys::paste();
}
