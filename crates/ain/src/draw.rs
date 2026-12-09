//! Small drawings shared by the pill and the widgets: rings, sparklines, bars.

use gpui_kit::{Bounds, Hsla, IntoElement, PathBuilder, Pixels, Styled, Window, canvas, point, px};

/// Values in `[0, max]` mapped into a box, newest on the right edge; `slots` values span the width.
pub fn points(values: &[f32], width: f32, height: f32, max: f32, slots: usize) -> Vec<(f32, f32)> {
    let step = width / (slots.max(2) - 1) as f32;
    values
        .iter()
        .enumerate()
        .map(|(i, value)| (width - (values.len() - 1 - i) as f32 * step, height - (value.clamp(0.0, max) / max) * height))
        .collect()
}

fn stroke(window: &mut Window, bounds: Bounds<Pixels>, line: &[(f32, f32)], width: f32, color: Hsla) {
    let Some(first) = line.first() else { return };
    let at = |(x, y): (f32, f32)| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(at(*first));
    for next in &line[1..] {
        path.line_to(at(*next));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// A line through recent values (0–100), newest on the right.
pub fn sparkline(values: Vec<f32>, width: f32, height: f32, slots: usize, color: Hsla) -> impl IntoElement {
    canvas(|_, _, _| (), move |bounds, (), window, _| stroke(window, bounds, &points(&values, width, height, 100.0, slots), 1.5, color))
        .w(px(width))
        .h(px(height))
}

/// Points along an arc of a circle, clockwise from the top; `turn` is the part of the circle covered.
fn arc(center: f32, radius: f32, turn: f32) -> Vec<(f32, f32)> {
    let steps = ((turn * 48.0).ceil() as usize).max(1);
    (0..=steps)
        .map(|i| {
            let angle = std::f32::consts::TAU * turn * i as f32 / steps as f32 - std::f32::consts::FRAC_PI_2;
            (center + radius * angle.cos(), center + radius * angle.sin())
        })
        .collect()
}

/// A ring filled clockwise to `progress` (0–1) over a faint track.
pub fn ring(progress: f32, size: f32, thickness: f32, track: Hsla, fill: Hsla) -> impl IntoElement {
    let progress = progress.clamp(0.0, 1.0);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let (center, radius) = (size / 2.0, (size - thickness) / 2.0);
            stroke(window, bounds, &arc(center, radius, 1.0), thickness, track);
            if progress > 0.0 {
                stroke(window, bounds, &arc(center, radius, progress), thickness, fill);
            }
        },
    )
    .w(px(size))
    .h(px(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_value_sits_on_the_right_edge() {
        let line = points(&[0.0, 50.0, 100.0], 24.0, 12.0, 100.0, 12);
        assert_eq!(line.last(), Some(&(24.0, 0.0)));
        assert_eq!(line[0].1, 12.0);
        assert!(line[0].0 < line[1].0 && line[1].0 < 24.0);
        // Out-of-range values stay inside the box.
        assert_eq!(points(&[250.0, -5.0], 10.0, 10.0, 100.0, 2), [(0.0, 0.0), (10.0, 10.0)]);
    }

    #[test]
    fn an_arc_starts_at_the_top_and_goes_clockwise() {
        let quarter = arc(8.0, 6.0, 0.25);
        let (first, last) = (quarter[0], quarter[quarter.len() - 1]);
        assert!((first.0 - 8.0).abs() < 1e-3 && (first.1 - 2.0).abs() < 1e-3);
        assert!((last.0 - 14.0).abs() < 1e-3 && (last.1 - 8.0).abs() < 1e-3);
    }
}
