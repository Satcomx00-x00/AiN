//! The windows commands show up in: the small launcher-style popup (the clipboard history's
//! picker) and the capture overlay (the screenshot editor), each on its command's shortcut.

mod cockpit;
mod editor;
mod ink;
mod native;
mod overlay;
pub mod overview;
pub mod palette;
mod picker;
mod popup;
pub mod toasts;
pub mod zones;

use std::sync::Arc;

use ain_core::popup::{Previous, Surface};
use gpui_kit::{App, Global};

use crate::app::Ain;

/// What the app keeps about its command windows.
#[derive(Default)]
struct Surfaces {
    /// Who had the focus before the popup or the overlay took it, to paste into afterwards.
    previous: Arc<Previous>,
    popup: popup::State,
    overlay: overlay::State,
    overview: overview::State,
    toasts: toasts::State,
}

impl Global for Surfaces {}

/// The overview's window while it is up, for `AIN_TRY_SHOT` to take a picture of.
#[cfg(all(debug_assertions, windows))]
pub fn overview_window(cx: &gpui_kit::App) -> Option<gpui_kit::AnyWindowHandle> {
    match &cx.try_global::<Surfaces>()?.overview {
        overview::State::Open { window, .. } => Some(*window),
        _ => None,
    }
}

/// Shows `command` where it belongs: in the popup at once, or over a fresh capture of the screen
/// under the pointer. An action has no window: its feature hears its key itself.
pub fn show(cx: &mut App, command: &str, surface: Surface) {
    match surface {
        Surface::Popup if command == cockpit::COMMAND => cockpit::show(cx),
        Surface::Popup if command == overview::COMMAND => overview::toggle(cx),
        Surface::Popup => popup::show(cx, command),
        Surface::Screen => overlay::capture(cx, command),
        Surface::Action => {}
    }
}

/// Puts clip `id` of the clipboard history back on the clipboard and, when the clipboard widget is
/// set to, pastes it into the app that had the focus before the window took it. Off the main
/// thread: another app may be holding the clipboard, and pasting waits for the focus to settle.
/// Call it once the window is out of the way.
fn paste_clip(cx: &mut App, id: u32) {
    let ain = cx.global::<Ain>();
    let (clipboard, paste) = (Arc::clone(&ain.services.clipboard), ain.settings.flag("clipboard", "paste", true));
    let previous = Arc::clone(&cx.default_global::<Surfaces>().previous);
    cx.background_executor()
        .spawn(async move {
            match clipboard.restore(id) {
                Ok(()) if paste => previous.paste(),
                Ok(()) => {}
                Err(e) => eprintln!("ain: couldn't copy the clip: {e}"),
            }
        })
        .detach();
}

/// The digit (1–9) a key of the top row stands for: by what it types with or without Shift, so a
/// layout that keeps its digits under Shift (AZERTY) picks the same things as one that doesn't.
fn digit(key: &str) -> Option<usize> {
    const UNSHIFTED: [&str; 9] = ["&", "é", "\"", "'", "(", "-", "è", "_", "ç"];
    match key.parse::<usize>() {
        Ok(digit @ 1..=9) if key.len() == 1 => Some(digit),
        _ => UNSHIFTED.iter().position(|unshifted| *unshifted == key).map(|at| at + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_digit_from_the_top_row_of_any_layout() {
        assert_eq!(["1", "5", "9"].map(digit), [Some(1), Some(5), Some(9)]);
        assert_eq!(["&", "é", "(", "ç"].map(digit), [Some(1), Some(2), Some(5), Some(9)]);
        assert_eq!(["0", "10", "+1", "a", "", "enter"].map(digit), [None; 6]);
    }
}
