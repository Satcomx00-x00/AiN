//! What the screenshot editor draws, without a window: the area chosen on the frozen screen, the
//! strokes made on it, their outlines, and the finished picture with the strokes painted in.
//! The editor shows the outlines with GPUI and `composite` paints the same ones in software, so
//! what is copied or saved matches what was on screen.

use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, PixmapMut, Transform};

/// A point, in image pixels unless said otherwise.
pub type Point = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pen,
    /// The highlighter: wide and translucent.
    Marker,
    Rect,
    Ellipse,
}

impl Tool {
    pub const ALL: [Self; 4] = [Self::Pen, Self::Marker, Self::Rect, Self::Ellipse];

    /// Shapes span their first and last point; the others follow the pointer.
    pub fn is_shape(self) -> bool {
        matches!(self, Self::Rect | Self::Ellipse)
    }

    /// How opaque its strokes are.
    pub fn alpha(self) -> f32 {
        if self == Self::Marker { MARKER_ALPHA } else { 1.0 }
    }
}

/// Something drawn: a freehand path, or a shape spanning its first and last point.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub tool: Tool,
    /// 0xRRGGBB.
    pub color: u32,
    /// In image pixels.
    pub width: f32,
    /// Never empty: a stroke starts where the pointer went down.
    pub points: Vec<Point>,
}

/// A part of the picture, in whole image pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// The colors to draw with, by name.
pub const CRAYONS: [(&str, u32); 8] = [
    ("Red", 0xff3b30),
    ("Orange", 0xff9500),
    ("Yellow", 0xffcc00),
    ("Green", 0x34c759),
    ("Blue", 0x0a84ff),
    ("Purple", 0xaf52de),
    ("White", 0xffffff),
    ("Black", 0x1c1c1e),
];
/// Pen widths in screen pixels; the highlighter draws `MARKER_SCALE` times wider and translucent.
pub const SIZES: [(&str, f32); 3] = [("Thin", 3.0), ("Medium", 6.0), ("Thick", 12.0)];
pub const MARKER_ALPHA: f32 = 0.35;
pub const MARKER_SCALE: f32 = 3.0;
/// Shapes smaller than this (image pixels) are a click, not a drag, and are dropped.
const MIN_SHAPE: f32 = 3.0;
/// A selection smaller than this (image pixels) counts as a click: capture the whole screen.
const MIN_AREA: u32 = 8;
/// Room kept around the picture while editing: the toolbar above, breathing space around.
pub const EDIT_TOP: f32 = 76.0;
pub const EDIT_MARGIN: f32 = 32.0;

/// Where a shape's dragged corner lands; with `square`, its sides are made equal (a square or a circle).
pub fn shape_end(from: Point, to: Point, square: bool) -> Point {
    if !square {
        return to;
    }
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let side = dx.abs().max(dy.abs());
    // A drag straight along one axis still opens the shape, down and to the right.
    let toward = |d: f32| if d < 0.0 { -1.0 } else { 1.0 };
    (from.0 + toward(dx) * side, from.1 + toward(dy) * side)
}

/// A rectangle from two corners, in either order, clamped to the image.
pub fn rect_from(a: Point, b: Point, width: u32, height: u32) -> Area {
    let clamp = |v: f32, max: u32| v.clamp(0.0, max as f32);
    let (x1, y1, x2, y2) = (clamp(a.0, width), clamp(a.1, height), clamp(b.0, width), clamp(b.1, height));
    Area {
        x: x1.min(x2).round() as u32,
        y: y1.min(y2).round() as u32,
        w: (x2 - x1).abs().round() as u32,
        h: (y2 - y1).abs().round() as u32,
    }
}

/// The selection to crop to, or `None` for the whole screen when it's too small to be a drag.
pub fn chosen_area(area: Option<Area>) -> Option<Area> {
    area.filter(|area| area.w >= MIN_AREA && area.h >= MIN_AREA)
}

/// The size on screen that shows an image at its real size, shrunk (never enlarged) to fit the
/// room available. `scale` is how many image pixels one screen pixel holds.
pub fn fit_size(width: u32, height: u32, scale: f32, room: (f32, f32)) -> (f32, f32) {
    let (w, h) = (width as f32 / scale, height as f32 / scale);
    let k = (room.0 / w).min(room.1 / h).min(1.0);
    ((w * k).round(), (h * k).round())
}

/// Where the picture sits in the window, in screen pixels, and its zoom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sheet {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Image pixels per screen pixel, so strokes look the same whatever the zoom.
    pub zoom: f32,
}

impl Sheet {
    /// The frozen screen, over the whole window.
    pub fn whole(window: (f32, f32), image_width: u32) -> Self {
        Self { x: 0.0, y: 0.0, w: window.0, h: window.1, zoom: if window.0 > 0.0 { image_width as f32 / window.0 } else { 1.0 } }
    }

    /// A `width`×`height` picture being edited: at its real size if it fits, centered under the toolbar.
    pub fn editing(window: (f32, f32), width: u32, height: u32, scale: f32) -> Self {
        let room = (window.0 - 2.0 * EDIT_MARGIN, window.1 - EDIT_TOP - EDIT_MARGIN);
        let (w, h) = fit_size(width, height, scale, room);
        let (x, y) = (((window.0 - w) / 2.0).round(), (EDIT_TOP + (room.1 - h) / 2.0).round());
        Self { x, y, w, h, zoom: if w > 0.0 { width as f32 / w } else { 1.0 } }
    }

    /// The image pixel under a point of the window.
    pub fn to_image(self, at: Point) -> Point {
        ((at.0 - self.x) * self.zoom, (at.1 - self.y) * self.zoom)
    }

    pub fn contains(self, at: Point) -> bool {
        at.0 >= self.x && at.0 < self.x + self.w && at.1 >= self.y && at.1 < self.y + self.h
    }
}

/// "Screenshot 2026-10-14 at 23.05.07.png", from a local date and time.
pub fn file_name(at: jiff::civil::DateTime) -> String {
    format!("Screenshot {:04}-{:02}-{:02} at {:02}.{:02}.{:02}.png", at.year(), at.month(), at.day(), at.hour(), at.minute(), at.second())
}

/// The drawings on a picture: those finished, and the one under the pointer.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Sketch {
    strokes: Vec<Stroke>,
    drawing: Option<Stroke>,
}

impl Sketch {
    /// Starts a stroke where the pointer went down.
    pub fn begin(&mut self, tool: Tool, color: u32, width: f32, at: Point) {
        self.drawing = Some(Stroke { tool, color, width, points: vec![at] });
    }

    /// Follows the pointer: a path grows, a shape keeps only its last corner (`square` makes its sides equal).
    pub fn extend(&mut self, to: Point, square: bool) {
        let Some(stroke) = &mut self.drawing else { return };
        if stroke.tool.is_shape() {
            let from = stroke.points[0];
            stroke.points.truncate(1);
            stroke.points.push(shape_end(from, to, square));
        } else {
            stroke.points.push(to);
        }
    }

    /// Keeps the stroke being drawn, unless it is a shape that was only a click.
    pub fn finish(&mut self) {
        let Some(stroke) = self.drawing.take() else { return };
        let (first, last) = (stroke.points[0], stroke.points[stroke.points.len() - 1]);
        let span = (last.0 - first.0).abs().max((last.1 - first.1).abs());
        if !(stroke.tool.is_shape() && span < MIN_SHAPE) {
            self.strokes.push(stroke);
        }
    }

    /// Drops the stroke being drawn.
    pub fn cancel(&mut self) {
        self.drawing = None;
    }

    pub fn is_drawing(&self) -> bool {
        self.drawing.is_some()
    }

    pub fn undo(&mut self) {
        self.strokes.pop();
    }

    pub fn clear(&mut self) {
        self.strokes.clear();
    }

    /// The finished strokes, oldest first: what ends up in the picture.
    pub fn strokes(&self) -> &[Stroke] {
        &self.strokes
    }

    /// Everything to show: the finished strokes, then the one being drawn.
    pub fn visible(&self) -> Vec<Stroke> {
        self.strokes.iter().chain(&self.drawing).cloned().collect()
    }
}

/// One step of an outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    Move(Point),
    Line(Point),
    Quad { ctrl: Point, to: Point },
    Cubic { ctrl1: Point, ctrl2: Point, to: Point },
    Close,
}

/// What a stroke looks like: a filled dot, or a line to stroke with round ends and corners.
#[derive(Debug, Clone, PartialEq)]
pub enum Trace {
    Dot { center: Point, radius: f32 },
    Line(Vec<Segment>),
}

/// How far a cubic curve's handles reach to round a quarter of a circle.
const KAPPA: f32 = 0.552_284_8;

/// A rectangle's outline with corners rounded by `radius`.
fn round_rect(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Vec<Segment> {
    if radius <= 0.0 {
        return vec![
            Segment::Move((x, y)),
            Segment::Line((x + w, y)),
            Segment::Line((x + w, y + h)),
            Segment::Line((x, y + h)),
            Segment::Close,
        ];
    }
    let (r, c) = (radius, radius * (1.0 - KAPPA));
    let (right, bottom) = (x + w, y + h);
    vec![
        Segment::Move((x + r, y)),
        Segment::Line((right - r, y)),
        Segment::Cubic { ctrl1: (right - c, y), ctrl2: (right, y + c), to: (right, y + r) },
        Segment::Line((right, bottom - r)),
        Segment::Cubic { ctrl1: (right, bottom - c), ctrl2: (right - c, bottom), to: (right - r, bottom) },
        Segment::Line((x + r, bottom)),
        Segment::Cubic { ctrl1: (x + c, bottom), ctrl2: (x, bottom - c), to: (x, bottom - r) },
        Segment::Line((x, y + r)),
        Segment::Cubic { ctrl1: (x, y + c), ctrl2: (x + c, y), to: (x + r, y) },
        Segment::Close,
    ]
}

/// An ellipse's outline, clockwise from its rightmost point.
fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Segment> {
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    vec![
        Segment::Move((cx + rx, cy)),
        Segment::Cubic { ctrl1: (cx + rx, cy + ky), ctrl2: (cx + kx, cy + ry), to: (cx, cy + ry) },
        Segment::Cubic { ctrl1: (cx - kx, cy + ry), ctrl2: (cx - rx, cy + ky), to: (cx - rx, cy) },
        Segment::Cubic { ctrl1: (cx - rx, cy - ky), ctrl2: (cx - kx, cy - ry), to: (cx, cy - ry) },
        Segment::Cubic { ctrl1: (cx + kx, cy - ry), ctrl2: (cx + rx, cy - ky), to: (cx + rx, cy) },
        Segment::Close,
    ]
}

/// A stroke's outline: shapes between their first and last point, paths smoothly through their
/// points (each point bends the line on its way to the midpoint of the next; the line ends on the
/// last point), a tap as a dot.
pub fn trace(stroke: &Stroke) -> Trace {
    let (first, rest) = (stroke.points[0], &stroke.points[1..]);
    if stroke.tool.is_shape() {
        let last = rest.last().copied().unwrap_or(first);
        let (x, y, w, h) = (first.0.min(last.0), first.1.min(last.1), (last.0 - first.0).abs(), (last.1 - first.1).abs());
        return Trace::Line(if stroke.tool == Tool::Ellipse {
            ellipse(x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0)
        } else {
            round_rect(x, y, w, h, stroke.width.min(w / 2.0).min(h / 2.0))
        });
    }
    let Some(last) = rest.last().copied() else {
        return Trace::Dot { center: first, radius: stroke.width / 2.0 };
    };
    let mut line = vec![Segment::Move(first)];
    line.extend(rest.windows(2).map(|pair| {
        let (p, q) = (pair[0], pair[1]);
        Segment::Quad { ctrl: p, to: ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0) }
    }));
    line.push(Segment::Line(last));
    Trace::Line(line)
}

/// The `area` of a `width`-wide RGBA image, as its own image.
pub fn crop(rgba: &[u8], width: u32, area: Area) -> Vec<u8> {
    let (row, left) = (width as usize * 4, area.x as usize * 4);
    let mut out = Vec::with_capacity(area.w as usize * area.h as usize * 4);
    for line in rgba.chunks_exact(row).skip(area.y as usize).take(area.h as usize) {
        out.extend_from_slice(&line[left..left + area.w as usize * 4]);
    }
    out
}

/// Paints `strokes` over a `width`×`height` RGBA picture, as the editor shows them: round ends
/// and corners, the highlighter translucent. A picture whose size doesn't match its pixels is
/// left as it is.
pub fn composite(rgba: &mut [u8], width: u32, height: u32, strokes: &[Stroke]) {
    let Some(mut pixmap) = PixmapMut::from_bytes(rgba, width, height) else { return };
    for stroke in strokes {
        let mut paint = Paint::default();
        let [_, r, g, b] = stroke.color.to_be_bytes();
        paint.set_color_rgba8(r, g, b, (stroke.tool.alpha() * 255.0).round() as u8);
        paint.anti_alias = true;
        match trace(stroke) {
            Trace::Dot { center, radius } => {
                if let Some(dot) = PathBuilder::from_circle(center.0, center.1, radius) {
                    pixmap.fill_path(&dot, &paint, FillRule::Winding, Transform::identity(), None);
                }
            }
            Trace::Line(segments) => {
                let mut path = PathBuilder::new();
                for segment in segments {
                    match segment {
                        Segment::Move(to) => path.move_to(to.0, to.1),
                        Segment::Line(to) => path.line_to(to.0, to.1),
                        Segment::Quad { ctrl, to } => path.quad_to(ctrl.0, ctrl.1, to.0, to.1),
                        Segment::Cubic { ctrl1, ctrl2, to } => path.cubic_to(ctrl1.0, ctrl1.1, ctrl2.0, ctrl2.1, to.0, to.1),
                        Segment::Close => path.close(),
                    }
                }
                let pen =
                    tiny_skia::Stroke { width: stroke.width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
                // A shape that is still a point has no outline to draw.
                if let Some(path) = path.finish() {
                    pixmap.stroke_path(&path, &paint, &pen, Transform::identity(), None);
                }
            }
        }
    }
}

/// A `width`×`height` RGBA picture as a PNG file.
pub fn png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    // The encoder takes a wrong size as a bug of its caller's: it is checked here.
    if (width as usize).checked_mul(height as usize).and_then(|pixels| pixels.checked_mul(4)) != Some(rgba.len()) {
        return Err(format!("{} bytes is not a {width}x{height} picture", rgba.len()));
    }
    let mut file = Vec::new();
    image::codecs::png::PngEncoder::new(&mut file)
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: u32 = CRAYONS[0].1;

    fn stroke(tool: Tool, width: f32, points: &[Point]) -> Stroke {
        Stroke { tool, color: RED, width, points: points.to_vec() }
    }

    /// A sketch after dragging through `points` with `tool` (the second element says Shift was held).
    fn dragged(sketch: &mut Sketch, tool: Tool, points: &[(Point, bool)]) {
        sketch.begin(tool, RED, 6.0, points[0].0);
        for (to, square) in &points[1..] {
            sketch.extend(*to, *square);
        }
        sketch.finish();
    }

    #[test]
    fn a_shape_follows_the_pointer_or_keeps_its_sides_equal() {
        assert_eq!(shape_end((10.0, 10.0), (40.0, 25.0), false), (40.0, 25.0));
        assert_eq!(shape_end((10.0, 10.0), (30.0, 20.0), true), (30.0, 30.0));
        // In any direction, even straight along an axis.
        assert_eq!(shape_end((10.0, 10.0), (10.0, 25.0), true), (25.0, 25.0));
        assert_eq!(shape_end((10.0, 10.0), (-8.0, 10.0), true), (-8.0, 28.0));
        assert_eq!(shape_end((10.0, 10.0), (0.0, 4.0), true), (0.0, 0.0));
    }

    #[test]
    fn an_area_spans_two_corners_in_either_order() {
        assert_eq!(rect_from((10.0, 10.0), (60.0, 40.0), 200, 100), Area { x: 10, y: 10, w: 50, h: 30 });
        assert_eq!(rect_from((60.0, 40.0), (10.0, 10.0), 200, 100), Area { x: 10, y: 10, w: 50, h: 30 });
        assert_eq!(rect_from((10.4, 10.6), (20.5, 30.2), 200, 100), Area { x: 10, y: 11, w: 10, h: 20 });
    }

    #[test]
    fn an_area_stays_inside_the_screen() {
        assert_eq!(rect_from((150.0, 50.0), (400.0, -20.0), 200, 100), Area { x: 150, y: 0, w: 50, h: 50 });
    }

    #[test]
    fn a_click_or_a_thin_drag_takes_the_whole_screen() {
        let area = |w, h| Some(Area { x: 10, y: 10, w, h });
        assert_eq!(chosen_area(area(50, 30)), area(50, 30));
        assert_eq!(chosen_area(area(8, 8)), area(8, 8));
        assert_eq!(chosen_area(area(0, 0)), None);
        assert_eq!(chosen_area(area(50, 1)), None);
        assert_eq!(chosen_area(area(7, 50)), None);
        assert_eq!(chosen_area(None), None);
    }

    #[test]
    fn a_picture_shows_at_its_real_size_or_shrinks_to_fit() {
        assert_eq!(fit_size(50, 30, 1.0, (960.0, 660.0)), (50.0, 30.0));
        // Never enlarged.
        assert_eq!(fit_size(200, 100, 1.0, (4000.0, 4000.0)), (200.0, 100.0));
        assert_eq!(fit_size(2000, 1000, 1.0, (960.0, 660.0)), (960.0, 480.0));
        assert_eq!(fit_size(1000, 2000, 1.0, (960.0, 660.0)), (330.0, 660.0));
        // On a zoomed screen, its real size is fewer screen pixels.
        assert_eq!(fit_size(300, 150, 1.5, (960.0, 660.0)), (200.0, 100.0));
    }

    #[test]
    fn the_frozen_screen_covers_the_window() {
        let sheet = Sheet::whole((100.0, 50.0), 200);
        assert_eq!(sheet, Sheet { x: 0.0, y: 0.0, w: 100.0, h: 50.0, zoom: 2.0 });
        // The frame is in screen pixels, the area in image pixels.
        assert_eq!(rect_from(sheet.to_image((10.0, 10.0)), sheet.to_image((40.0, 30.0)), 200, 100), Area { x: 20, y: 20, w: 60, h: 40 });
    }

    #[test]
    fn the_edited_picture_is_centered_under_the_toolbar() {
        let sheet = Sheet::editing((1024.0, 768.0), 50, 30, 1.0);
        assert_eq!(sheet, Sheet { x: 487.0, y: 391.0, w: 50.0, h: 30.0, zoom: 1.0 });
        assert_eq!(sheet.to_image((492.0, 396.0)), (5.0, 5.0));
        assert!(sheet.contains((487.0, 391.0)) && !sheet.contains((537.0, 391.0)) && !sheet.contains((486.0, 400.0)));
        // Too large for the window: shrunk, so one screen pixel holds several of the image's.
        let sheet = Sheet::editing((1024.0, 768.0), 2000, 1000, 1.0);
        assert_eq!((sheet.w, sheet.h, sheet.zoom), (960.0, 480.0, 2000.0 / 960.0));
        assert_eq!((sheet.x, sheet.y), (32.0, 166.0));
    }

    #[test]
    fn names_a_file_after_the_local_time() {
        assert_eq!(file_name(jiff::civil::date(2026, 10, 14).at(23, 5, 7, 0)), "Screenshot 2026-10-14 at 23.05.07.png");
    }

    #[test]
    fn a_pen_line_runs_smoothly_through_the_dragged_points() {
        let line = stroke(Tool::Pen, 6.0, &[(5.0, 5.0), (10.0, 8.0), (20.0, 12.0), (30.0, 10.0)]);
        assert_eq!(
            trace(&line),
            Trace::Line(vec![
                Segment::Move((5.0, 5.0)),
                Segment::Quad { ctrl: (10.0, 8.0), to: (15.0, 10.0) },
                Segment::Quad { ctrl: (20.0, 12.0), to: (25.0, 11.0) },
                Segment::Line((30.0, 10.0)),
            ])
        );
        let short = stroke(Tool::Marker, 18.0, &[(5.0, 5.0), (20.0, 5.0)]);
        assert_eq!(trace(&short), Trace::Line(vec![Segment::Move((5.0, 5.0)), Segment::Line((20.0, 5.0))]));
    }

    #[test]
    fn a_tap_leaves_a_dot() {
        assert_eq!(trace(&stroke(Tool::Pen, 6.0, &[(5.0, 5.0)])), Trace::Dot { center: (5.0, 5.0), radius: 3.0 });
    }

    #[test]
    fn the_highlighter_is_translucent() {
        assert_eq!(Tool::Marker.alpha(), 0.35);
        assert!(Tool::ALL.into_iter().filter(|tool| *tool != Tool::Marker).all(|tool| tool.alpha() == 1.0));
    }

    /// The box an outline covers: (left, top, right, bottom).
    fn extent(trace: &Trace) -> (f32, f32, f32, f32) {
        let Trace::Line(segments) = trace else { panic!("not a line") };
        let ends = segments.iter().filter_map(|segment| match segment {
            Segment::Move(to) | Segment::Line(to) | Segment::Quad { to, .. } | Segment::Cubic { to, .. } => Some(*to),
            Segment::Close => None,
        });
        ends.fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |(l, t, r, b), (x, y)| (l.min(x), t.min(y), r.max(x), b.max(y)))
    }

    #[test]
    fn a_rectangle_spans_the_drag_keeping_only_its_last_corner() {
        let mut sketch = Sketch::default();
        dragged(&mut sketch, Tool::Rect, &[((10.0, 10.0), false), ((40.0, 25.0), false), ((30.0, 20.0), false)]);
        assert_eq!(sketch.strokes()[0].points, [(10.0, 10.0), (30.0, 20.0)]);
        let outline = trace(&sketch.strokes()[0]);
        assert_eq!(extent(&outline), (10.0, 10.0, 30.0, 20.0));
        // Corners rounded by the pen's width, at most half the shorter side: here 5.
        let Trace::Line(segments) = outline else { panic!("not a line") };
        assert_eq!(segments[0], Segment::Move((15.0, 10.0)));
        assert_eq!(segments[1], Segment::Line((25.0, 10.0)));
        assert_eq!(segments.last(), Some(&Segment::Close));
    }

    #[test]
    fn shift_makes_a_square_in_any_direction() {
        let mut sketch = Sketch::default();
        dragged(&mut sketch, Tool::Rect, &[((10.0, 10.0), false), ((30.0, 20.0), true)]);
        dragged(&mut sketch, Tool::Rect, &[((10.0, 10.0), false), ((10.0, 25.0), true)]);
        dragged(&mut sketch, Tool::Rect, &[((10.0, 10.0), false), ((-8.0, 10.0), true)]);
        let boxes: Vec<_> = sketch.strokes().iter().map(|stroke| extent(&trace(stroke))).collect();
        assert_eq!(boxes, [(10.0, 10.0, 30.0, 30.0), (10.0, 10.0, 25.0, 25.0), (-8.0, 10.0, 10.0, 28.0)]);
    }

    #[test]
    fn an_ellipse_fits_inside_the_dragged_box() {
        let mut sketch = Sketch::default();
        dragged(&mut sketch, Tool::Ellipse, &[((30.0, 20.0), false), ((10.0, 10.0), false)]);
        let outline = trace(&sketch.strokes()[0]);
        assert_eq!(extent(&outline), (10.0, 10.0, 30.0, 20.0));
        let Trace::Line(segments) = outline else { panic!("not a line") };
        assert_eq!(segments[0], Segment::Move((30.0, 15.0)));
        assert_eq!(segments.len(), 6);
    }

    #[test]
    fn a_shape_shows_from_the_moment_it_is_pressed_but_a_click_leaves_none() {
        let mut sketch = Sketch::default();
        sketch.begin(Tool::Ellipse, RED, 6.0, (10.0, 10.0));
        assert!(sketch.is_drawing());
        assert_eq!(sketch.visible().len(), 1);
        assert_eq!(extent(&trace(&sketch.visible()[0])), (10.0, 10.0, 10.0, 10.0));
        sketch.finish();
        dragged(&mut sketch, Tool::Rect, &[((10.0, 10.0), false), ((11.0, 12.0), false)]);
        assert!(sketch.strokes().is_empty() && sketch.visible().is_empty() && !sketch.is_drawing());
        // A pen tap, though, is a dot worth keeping.
        dragged(&mut sketch, Tool::Pen, &[((10.0, 10.0), false)]);
        assert_eq!(sketch.strokes().len(), 1);
    }

    #[test]
    fn a_line_shows_while_it_is_drawn_and_is_dropped_when_the_pointer_is_lost() {
        let mut sketch = Sketch::default();
        sketch.begin(Tool::Pen, RED, 6.0, (5.0, 5.0));
        sketch.extend((9.0, 5.0), false);
        sketch.extend((12.0, 5.0), false);
        assert_eq!(sketch.visible()[0].points, [(5.0, 5.0), (9.0, 5.0), (12.0, 5.0)]);
        assert!(sketch.strokes().is_empty());
        sketch.cancel();
        sketch.finish();
        assert!(sketch.visible().is_empty());
        // Nothing to follow without a stroke.
        sketch.extend((20.0, 5.0), false);
        assert!(sketch.visible().is_empty());
    }

    #[test]
    fn undoes_the_last_drawing_and_clears_them_all() {
        let mut sketch = Sketch::default();
        for at in [(1.0, 1.0), (2.0, 2.0), (3.0, 3.0)] {
            dragged(&mut sketch, Tool::Pen, &[(at, false)]);
        }
        sketch.undo();
        let firsts = |sketch: &Sketch| sketch.strokes().iter().map(|stroke| stroke.points[0]).collect::<Vec<_>>();
        assert_eq!(firsts(&sketch), [(1.0, 1.0), (2.0, 2.0)]);
        sketch.undo();
        sketch.undo();
        sketch.undo();
        assert!(sketch.strokes().is_empty());
        dragged(&mut sketch, Tool::Pen, &[((4.0, 4.0), false)]);
        dragged(&mut sketch, Tool::Pen, &[((5.0, 5.0), false)]);
        sketch.clear();
        assert!(sketch.strokes().is_empty());
    }

    /// A `width`×`height` picture where each pixel tells its place: (x, y, 0, 255).
    fn gradient(width: u32, height: u32) -> Vec<u8> {
        (0..height).flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, 0, 255])).collect()
    }

    #[test]
    fn crops_the_chosen_area_out_of_the_screen() {
        let cropped = crop(&gradient(8, 6), 8, Area { x: 2, y: 1, w: 3, h: 2 });
        assert_eq!(cropped, [[2, 1, 0, 255], [3, 1, 0, 255], [4, 1, 0, 255], [2, 2, 0, 255], [3, 2, 0, 255], [4, 2, 0, 255]].concat());
        assert_eq!(crop(&gradient(8, 6), 8, Area { x: 0, y: 0, w: 8, h: 6 }), gradient(8, 6));
    }

    fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * width + x) * 4) as usize;
        [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
    }

    const WHITE: [u8; 4] = [255, 255, 255, 255];

    #[test]
    fn paints_a_rectangle_on_the_picture_and_nothing_else() {
        let (width, height) = (40, 30);
        let mut picture = vec![255; (width * height * 4) as usize];
        composite(&mut picture, width, height, &[stroke(Tool::Rect, 2.0, &[(10.0, 8.0), (30.0, 22.0)])]);
        let at = |x, y| pixel(&picture, width, x, y);
        // The crayon's red, along the four sides (the line is 2 px wide, centered on the edge).
        for (x, y) in [(20, 7), (20, 8), (20, 21), (20, 22), (9, 15), (10, 15), (29, 15), (30, 15)] {
            assert_eq!(at(x, y), [0xff, 0x3b, 0x30, 255], "({x}, {y})");
        }
        // Inside and outside stay as they were.
        for (x, y) in [(20, 15), (13, 11), (27, 19), (0, 0), (39, 29), (20, 4), (5, 15), (34, 15), (20, 26)] {
            assert_eq!(at(x, y), WHITE, "({x}, {y})");
        }
    }

    #[test]
    fn the_highlighter_lets_the_picture_show_through() {
        let (width, height) = (40, 30);
        let mut picture = vec![255; (width * height * 4) as usize];
        composite(&mut picture, width, height, &[stroke(Tool::Marker, 8.0, &[(10.0, 15.0), (30.0, 15.0)])]);
        let [r, g, b, a] = pixel(&picture, width, 20, 15);
        // 35% red over white.
        let mixed = |crayon: f32| (255.0 + (crayon - 255.0) * 0.35).round() as i32;
        assert!(
            (r as i32 - mixed(255.0)).abs() <= 1 && (g as i32 - mixed(59.0)).abs() <= 1 && (b as i32 - mixed(48.0)).abs() <= 1,
            "{r} {g} {b}"
        );
        assert_eq!(a, 255);
        // Round ends reach half the width past the last point, and no further.
        assert_ne!(pixel(&picture, width, 32, 15), WHITE);
        assert_eq!(pixel(&picture, width, 35, 15), WHITE);
        assert_eq!(pixel(&picture, width, 20, 22), WHITE);
    }

    #[test]
    fn paints_dots_ellipses_and_strokes_in_order() {
        let (width, height) = (40, 30);
        let mut picture = vec![255; (width * height * 4) as usize];
        let blue = Stroke { color: CRAYONS[4].1, ..stroke(Tool::Pen, 6.0, &[(20.0, 15.0)]) };
        composite(&mut picture, width, height, &[stroke(Tool::Pen, 12.0, &[(20.0, 15.0)]), blue]);
        // The later dot covers the middle of the earlier one.
        assert_eq!(pixel(&picture, width, 20, 15), [0x0a, 0x84, 0xff, 255]);
        assert_eq!(pixel(&picture, width, 24, 15), [0xff, 0x3b, 0x30, 255]);
        assert_eq!(pixel(&picture, width, 28, 15), WHITE);

        let mut picture = vec![255; (width * height * 4) as usize];
        composite(&mut picture, width, height, &[stroke(Tool::Ellipse, 2.0, &[(10.0, 5.0), (30.0, 25.0)])]);
        assert_eq!(pixel(&picture, width, 20, 5), [0xff, 0x3b, 0x30, 255]);
        assert_eq!(pixel(&picture, width, 10, 15), [0xff, 0x3b, 0x30, 255]);
        assert_eq!(pixel(&picture, width, 20, 15), WHITE);
        // The box's corner is outside the circle.
        assert_eq!(pixel(&picture, width, 11, 6), WHITE);
    }

    #[test]
    fn leaves_a_picture_alone_when_there_is_nothing_to_paint_or_its_size_is_wrong() {
        let mut picture = gradient(8, 6);
        composite(&mut picture, 8, 6, &[]);
        assert_eq!(picture, gradient(8, 6));
        composite(&mut picture, 9, 6, &[stroke(Tool::Pen, 4.0, &[(3.0, 3.0)])]);
        assert_eq!(picture, gradient(8, 6));
    }

    #[test]
    fn encodes_the_picture_as_a_png_that_reads_back_the_same() {
        let picture = gradient(8, 6);
        let file = png(&picture, 8, 6).expect("a PNG");
        assert!(file.starts_with(&[0x89, b'P', b'N', b'G']));
        let read = image::load_from_memory(&file).expect("a readable PNG").into_rgba8();
        assert_eq!((read.width(), read.height(), read.into_raw()), (8, 6, picture.clone()));
        assert!(png(&picture, 9, 6).is_err());
    }
}
