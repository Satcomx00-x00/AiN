//! The parts of the island's window that take input: the pill, centered at the top, and the
//! bubbles beside or under it. Clicks anywhere else go through to what's under the window.

/// Extra logical pixels around the pill or panel that still take input. On GNOME/XWayland the
/// compositor only sends pointer events inside the shaped input region, so a shape flush with the
/// visible edge makes pointer enter/leave fire as the pointer crosses a one-pixel boundary; this
/// band is the hysteresis: the pointer can leave the visible edge before the window turns
/// click-through, and come back without the island folding.
pub const INPUT_MARGIN: f64 = 8.0;

/// A part of the window that takes input besides the pill (a bubble), in logical px from its top left.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The part of the window at `canvas` (width, height) that takes input: `region`, centered at the
/// top, plus `INPUT_MARGIN` on the sides and below, as (x, y, width, height) in whole logical
/// pixels. The window keeps its size and place.
pub fn input_rect(canvas: (f64, f64), region: (f64, f64)) -> (i32, i32, i32, i32) {
    let width = (region.0 + 2.0 * INPUT_MARGIN).min(canvas.0).ceil();
    let height = (region.1 + INPUT_MARGIN).min(canvas.1).ceil();
    (((canvas.0 - width) / 2.0).floor() as i32, 0, width as i32, height as i32)
}

/// An `area` of the window at `canvas`, in whole pixels and within it, with the same
/// `INPUT_MARGIN` around it; none when nothing of it is left.
pub fn area_rect(canvas: (f64, f64), area: Area) -> Option<(i32, i32, i32, i32)> {
    let left = (area.x - INPUT_MARGIN).max(0.0).floor();
    let top = (area.y - INPUT_MARGIN).max(0.0).floor();
    let right = ((area.x + area.width + INPUT_MARGIN).min(canvas.0)).ceil();
    let bottom = ((area.y + area.height + INPUT_MARGIN).min(canvas.1)).ceil();
    (right > left && bottom > top).then_some((left as i32, top as i32, (right - left) as i32, (bottom - top) as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area { x, y, width, height }
    }

    #[test]
    fn input_is_top_centered_in_the_canvas() {
        // The shaped region carries INPUT_MARGIN on each side and below the pill.
        assert_eq!(input_rect((472.0, 384.0), (220.0, 32.0)), (118, 0, 236, 40));
        assert_eq!(input_rect((472.0, 384.0), (219.5, 31.2)), (118, 0, 236, 40));
        assert_eq!(input_rect((200.0, 32.0), (472.0, 384.0)), (0, 0, 200, 32));
    }

    #[test]
    fn areas_are_whole_pixels_within_the_canvas() {
        let canvas = (1000.0, 400.0);
        assert_eq!(area_rect(canvas, area(10.4, 2.6, 340.2, 100.0)), Some((2, 0, 357, 111)));
        assert_eq!(area_rect(canvas, area(900.0, 300.0, 340.0, 200.0)), Some((892, 292, 108, 108)));
        assert_eq!(area_rect(canvas, area(1200.0, 0.0, 40.0, 40.0)), None);
    }
}
