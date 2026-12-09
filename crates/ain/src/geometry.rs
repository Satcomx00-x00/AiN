//! Sizes of the island: the folded pill at each size, the open panel, and the window around them.

use crate::config::PillSize;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

pub const fn size(width: f32, height: f32) -> Size {
    Size { width, height }
}

/// The island's resting size before any setting applies, and whether a hardware notch dictates it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hardware {
    pub width: f32,
    pub height: f32,
    pub has_notch: bool,
}

/// Where no notch says otherwise.
pub const DEFAULT_HARDWARE: Hardware = Hardware { width: 200.0, height: 32.0, has_notch: false };

/// The folded pill at the chosen size: what a style starts from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pill {
    pub width: f32,
    pub height: f32,
    /// A hardware notch sets the height; the width leaves room for glances beside it.
    pub has_notch: bool,
    /// Content scale of the chosen size (1 for Normal).
    pub scale: f32,
}

pub const EXPANDED: Size = size(420.0, 156.0);

/// The tallest open panel a tab may ask for.
pub const TALLEST: f32 = 340.0;

/// The open panel's height for a tab that asks for `asked`: never below the usual one, nor above `TALLEST`.
pub fn panel_height(asked: Option<f32>) -> f32 {
    match asked {
        Some(asked) if asked.is_finite() => asked.clamp(EXPANDED.height, TALLEST).round(),
        _ => EXPANDED.height,
    }
}

/// Room on each side of a hardware notch for the collapsed glance text.
pub const GLANCE: f32 = 64.0;

/// Width of the inverted top corners drawn outside the pill, at the Normal size.
pub const EAR: f32 = 10.0;

/// Extra window room while open, so the spring overshoot isn't clipped.
pub const SLACK: f32 = 16.0;

/// Extra collapsed width while a glance asks to be wide (a live activity), at the Normal size.
pub const WIDE: f32 = 96.0;

/// How each pill size scales the pill: its height and content, and its width.
pub fn factors(pill_size: PillSize) -> (f32, f32) {
    match pill_size {
        PillSize::Low => (0.625, 0.8),
        PillSize::Normal => (1.0, 1.0),
        PillSize::Large => (1.375, 1.3),
    }
}

/// The folded pill at the chosen size. A hardware notch keeps its own size, plus room for glances beside it.
pub fn pill_of(hardware: Hardware, pill_size: PillSize) -> Pill {
    if hardware.has_notch {
        return Pill { width: hardware.width + 2.0 * GLANCE, height: hardware.height, has_notch: true, scale: 1.0 };
    }
    let (scale, width) = factors(pill_size);
    Pill { width: (hardware.width * width).round(), height: (hardware.height * scale).round(), has_notch: false, scale }
}

/// Size of the pill itself, from the style's folded size; open, it is never narrower than folded,
/// with a `panel` that tall under it.
pub fn size_for(open: bool, folded: Size, wide: bool, scale: f32, panel: f32) -> Size {
    if open {
        return size(EXPANDED.width.max(folded.width), folded.height + panel);
    }
    size(folded.width + if wide { (WIDE * scale).round() } else { 0.0 }, folded.height)
}

/// Width of each ear at `scale`, rounded up so the window never clips it.
pub fn ear_for(scale: f32) -> f32 {
    (EAR * scale).ceil()
}

/// Size of the window area that holds the pill.
pub fn frame(pill: Size, open: bool, scale: f32) -> Size {
    let pad = if open { SLACK } else { 0.0 };
    size(pill.width + 2.0 * (ear_for(scale) + pad), pill.height + pad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_size_scales_the_pill() {
        assert_eq!(pill_of(DEFAULT_HARDWARE, PillSize::Normal), Pill { width: 200.0, height: 32.0, has_notch: false, scale: 1.0 });
        assert_eq!(pill_of(DEFAULT_HARDWARE, PillSize::Low), Pill { width: 160.0, height: 20.0, has_notch: false, scale: 0.625 });
        assert_eq!(pill_of(DEFAULT_HARDWARE, PillSize::Large), Pill { width: 260.0, height: 44.0, has_notch: false, scale: 1.375 });
    }

    #[test]
    fn a_notch_keeps_its_size_and_makes_room_beside_it() {
        let notch = Hardware { width: 180.0, height: 38.0, has_notch: true };
        assert_eq!(pill_of(notch, PillSize::Large), Pill { width: 308.0, height: 38.0, has_notch: true, scale: 1.0 });
    }

    #[test]
    fn open_it_is_the_panel_under_the_folded_row() {
        let folded = size(200.0, 32.0);
        assert_eq!(size_for(true, folded, false, 1.0, EXPANDED.height), size(420.0, 188.0));
        assert_eq!(size_for(true, size(500.0, 32.0), false, 1.0, 200.0), size(500.0, 232.0));
        assert_eq!(size_for(false, folded, true, 1.0, EXPANDED.height), size(296.0, 32.0));
        assert_eq!(size_for(false, folded, true, 0.625, EXPANDED.height), size(260.0, 32.0));
    }

    #[test]
    fn a_tab_gets_the_height_it_asks_for_within_limits() {
        assert_eq!(panel_height(None), 156.0);
        assert_eq!(panel_height(Some(100.0)), 156.0);
        assert_eq!(panel_height(Some(240.4)), 240.0);
        assert_eq!(panel_height(Some(900.0)), TALLEST);
        assert_eq!(panel_height(Some(f32::NAN)), 156.0);
    }

    #[test]
    fn the_window_holds_the_ears_and_some_slack_when_open() {
        assert_eq!(frame(size(200.0, 32.0), false, 1.0), size(220.0, 32.0));
        assert_eq!(frame(size(420.0, 188.0), true, 1.0), size(472.0, 204.0));
        assert_eq!(frame(size(260.0, 44.0), false, 1.375), size(288.0, 44.0));
    }
}
