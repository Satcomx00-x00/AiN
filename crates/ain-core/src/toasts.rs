//! Where the window that shows notifications as toasts goes: in a corner of the screen the island
//! is on. The app crate owns the window (it never takes the focus, so a toast can't steal what the
//! user is typing) and sizes and places it as `place` says.

use serde::{Deserialize, Serialize};

/// Room between the toasts and the screen's edges (and the taskbar, or GNOME's top bar), in logical px.
pub const MARGIN: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Self; 4] = [Self::TopLeft, Self::TopRight, Self::BottomLeft, Self::BottomRight];

    /// Its name in the settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
        }
    }

    pub fn top(self) -> bool {
        matches!(self, Corner::TopLeft | Corner::TopRight)
    }

    pub fn left(self) -> bool {
        matches!(self, Corner::TopLeft | Corner::BottomLeft)
    }
}

/// Where a window of `size` goes in `corner` of the work area (`origin`, `area`), `margin` from its
/// edges; all in device pixels.
pub fn corner_position(origin: (i32, i32), area: (u32, u32), size: (u32, u32), margin: u32, corner: Corner) -> (i32, i32) {
    // From the near edge, or the far one; never off the area's start when the window is too big.
    let near = |room: u32, used: u32| margin.min(room.saturating_sub(used)) as i32;
    let far = |room: u32, used: u32| room.saturating_sub(used).saturating_sub(margin) as i32;
    let x = if corner.left() { near(area.0, size.0) } else { far(area.0, size.0) };
    let y = if corner.top() { near(area.1, size.1) } else { far(area.1, size.1) };
    (origin.0 + x, origin.1 + y)
}

/// The toast window's size and top-left corner, in device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub position: (i32, i32),
    pub size: (u32, u32),
}

/// Sizes the toast window to its toasts (`width` × `height`, logical px) and puts it in `corner`
/// of a screen's work area (`origin`, `area`, in device pixels, at `scale`), above the taskbar;
/// none when there is nothing to show: the window hides.
pub fn place(origin: (i32, i32), area: (u32, u32), scale: f64, corner: Corner, width: f64, height: f64) -> Option<Placement> {
    if height <= 0.0 || width <= 0.0 {
        return None;
    }
    let height = height.min(f64::from(area.1) / scale - 2.0 * MARGIN);
    let size = ((width * scale).round().max(0.0) as u32, (height * scale).round().max(0.0) as u32);
    Some(Placement { position: corner_position(origin, area, size, (MARGIN * scale).round() as u32, corner), size })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: (i32, i32) = (1920, 0);
    const AREA: (u32, u32) = (2560, 1400);
    const TOASTS: (u32, u32) = (384, 200);

    #[test]
    fn puts_toasts_in_each_corner_of_the_work_area() {
        assert_eq!(corner_position(ORIGIN, AREA, TOASTS, 24, Corner::TopLeft), (1920 + 24, 24));
        assert_eq!(corner_position(ORIGIN, AREA, TOASTS, 24, Corner::TopRight), (1920 + 2560 - 384 - 24, 24));
        assert_eq!(corner_position(ORIGIN, AREA, TOASTS, 24, Corner::BottomLeft), (1920 + 24, 1400 - 200 - 24));
        assert_eq!(corner_position(ORIGIN, AREA, TOASTS, 24, Corner::BottomRight), (1920 + 2560 - 384 - 24, 1400 - 200 - 24));
    }

    #[test]
    fn keeps_a_too_big_window_on_screen() {
        let small = (300, 150);
        assert_eq!(corner_position((0, 0), small, TOASTS, 24, Corner::BottomRight), (0, 0));
        assert_eq!(corner_position((0, 0), small, TOASTS, 24, Corner::TopLeft), (0, 0));
    }

    #[test]
    fn sizes_the_window_to_its_toasts_within_the_work_area() {
        assert_eq!(place(ORIGIN, AREA, 2.0, Corner::TopLeft, 192.0, 0.0), None, "nothing to show");
        let placed = place(ORIGIN, AREA, 2.0, Corner::BottomRight, 192.0, 100.0).unwrap();
        assert_eq!(placed, Placement { position: (1920 + 2560 - 384 - 24, 1400 - 200 - 24), size: TOASTS });
        // Taller than the screen: as tall as the work area less its margins.
        let tall = place(ORIGIN, AREA, 2.0, Corner::TopLeft, 192.0, 5000.0).unwrap();
        assert_eq!(tall, Placement { position: (1920 + 24, 24), size: (384, 1400 - 48) });
    }

    #[test]
    fn reads_corners_as_the_settings_write_them() {
        assert_eq!(serde_json::from_str::<Corner>("\"bottom-left\"").unwrap(), Corner::BottomLeft);
        assert!(serde_json::from_str::<Corner>("\"middle\"").is_err());
    }
}
