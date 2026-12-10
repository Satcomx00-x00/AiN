//! The windows commands show up in: the small launcher-style popup (the clipboard history's
//! picker) and the capture overlay (the screenshot editor), each on its command's shortcut.

mod cockpit;
mod editor;
mod ink;
mod native;
mod overlay;
pub mod palette;
mod picker;
mod popup;
pub mod toasts;
pub mod zones;

use std::sync::Arc;

use ain_core::popup::{Previous, Surface};
use gpui_kit::{App, Global};

/// What the app keeps about its command windows.
#[derive(Default)]
struct Surfaces {
    /// Who had the focus before the popup or the overlay took it, to paste into afterwards.
    previous: Arc<Previous>,
    popup: popup::State,
    overlay: overlay::State,
    toasts: toasts::State,
}

impl Global for Surfaces {}

/// Shows `command` where it belongs: in the popup at once, or over a fresh capture of the screen
/// under the pointer. An action has no window: its feature hears its key itself.
pub fn show(cx: &mut App, command: &str, surface: Surface) {
    match surface {
        Surface::Popup if command == cockpit::COMMAND => cockpit::show(cx),
        Surface::Popup => popup::show(cx, command),
        Surface::Screen => overlay::capture(cx, command),
        Surface::Action => {}
    }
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
