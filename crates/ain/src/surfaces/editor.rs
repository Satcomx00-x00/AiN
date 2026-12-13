//! The capture tool. First the frozen screen: drag to choose an area (a click takes everything);
//! releasing the mouse opens the editor on that area to draw on it, then copy or save the result.

use std::{sync::Arc, time::Duration};

use ain_core::{capture, features::clipboard::checked_image};
use gpui_kit::{
    AnyElement, App, AppContext, Bounds, BoxShadow, Context, CursorStyle, Div, FocusHandle, FontWeight, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, LineCap, LineJoin, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder,
    PathStyle, Pixels, Point, Render, RenderImage, SharedString, Stateful, StatefulInteractiveElement, StrokeOptions, Styled, Window,
    black, canvas, div, fill, hsla, img, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px, rgb, size, white,
};

use super::{
    Surfaces, digit,
    ink::{self, Area, CRAYONS, MARKER_SCALE, SIZES, Segment, Sheet, Sketch, Stroke, Tool, Trace},
    overlay::Picture,
};
use crate::{
    app::Ain,
    ui::{self, Look, color, mix},
};

/// How long a message stays up.
const TOAST: Duration = Duration::from_millis(1600);
/// How long "Copied" shows before the overlay closes by itself.
const CLOSE_AFTER_COPY: Duration = Duration::from_millis(650);
/// An area shows its frame once it is at least this big (image pixels).
const MIN_FRAME: u32 = 2;

const FG: u32 = 0xf5f5f7;
const MUTED: u32 = 0x8e8e93;
/// What floats over the picture: the toolbar, the hint, the messages.
const PANEL: u32 = 0x0e0e10;

const RESELECT: &str = r#"<path d="M2.5 5V2.5H5M11 2.5h2.5V5M13.5 11v2.5H11M5 13.5H2.5V11"/>"#;
const UNDO: &str = r#"<path d="M5.5 4L2.5 7l3 3"/><path d="M2.5 7H10a3.5 3.5 0 0 1 0 7H8"/>"#;
const CLEAR: &str = r#"<path d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.75 9h5.5l.75-9"/>"#;
const COPY: &str =
    r#"<rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M10.5 5.5V3.5a1 1 0 0 0-1-1h-6a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2"/>"#;
const SAVE: &str = r#"<path d="M8 2.5v8M4.75 7.5L8 10.75l3.25-3.25"/><path d="M2.75 12.5v1h10.5v-1"/>"#;
const CLOSE: &str = r#"<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>"#;

/// A tool's icon, its name with its key, and the key itself.
fn tool_face(tool: Tool) -> (&'static str, &'static str, &'static str) {
    match tool {
        Tool::Pen => (r#"<path d="M3 13l1-3.5 7.5-7.5 2.5 2.5L6.5 12z"/><path d="M10 3.5l2.5 2.5"/>"#, "Pen (P)", "p"),
        Tool::Marker => (r#"<path d="M4 11.5l6.5-6.5 2 2L6 13.5H4z"/><path d="M2.5 14h11"/>"#, "Highlighter (H)", "h"),
        Tool::Rect => (r#"<rect x="2.5" y="3.5" width="11" height="9" rx="1.5"/>"#, "Rectangle (R) — hold Shift for a square", "r"),
        Tool::Ellipse => (r#"<ellipse cx="8" cy="8" rx="5.75" ry="4.75"/>"#, "Ellipse (O) — hold Shift for a circle", "o"),
    }
}

/// The key that goes with C, S and Z here.
fn command_key() -> &'static str {
    "Ctrl"
}

/// What a key asks of the editor while a picture is being drawn on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ask {
    Copy,
    Save,
    Undo,
    Reselect,
    Close,
    Tool(Tool),
    Color(u32),
}

/// What `key` asks for, with Ctrl or Cmd held (`command`) or not. Letters and digits alone pick
/// tools and colors; with Ctrl they are left to the system, but for copy, save and undo.
fn asked(key: &str, command: bool) -> Option<Ask> {
    if command {
        return match key {
            "c" => Some(Ask::Copy),
            "s" => Some(Ask::Save),
            "z" => Some(Ask::Undo),
            _ => None,
        };
    }
    match key {
        "escape" => Some(Ask::Close),
        "n" => Some(Ask::Reselect),
        _ => Tool::ALL
            .into_iter()
            .find(|tool| tool_face(*tool).2 == key)
            .map(Ask::Tool)
            .or_else(|| digit(key).and_then(|digit| CRAYONS.get(digit - 1)).map(|(_, crayon)| Ask::Color(*crayon))),
    }
}

pub struct Editor {
    focus: FocusHandle,
    /// The frozen screen.
    full: Picture,
    /// The part being drawn on, once an area was chosen: until then, the screen waits for one.
    edited: Option<Picture>,
    tool: Tool,
    color: u32,
    /// The pen's width, in screen pixels.
    size: f32,
    sketch: Sketch,
    /// Where the drag choosing an area began, in image pixels.
    anchor: Option<ink::Point>,
    area: Option<Area>,
    /// The message shown, and which one it is, so only its own timeout takes it down.
    toast: Option<(SharedString, u64)>,
    said: u64,
    /// Pictures no longer shown, whose copy the window still holds.
    retired: Vec<Arc<RenderImage>>,
}

impl Editor {
    pub fn new(full: Picture, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Focused, so shortcuts work without clicking first.
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Like the popup, the overlay goes when another window takes the focus; only once it had it.
        let mut was_active = false;
        cx.observe_window_activation(window, move |editor, window, cx| {
            if window.is_window_active() {
                was_active = true;
            } else if std::mem::take(&mut was_active) {
                editor.close(window, cx);
            }
        })
        .detach();
        Self {
            focus,
            full,
            edited: None,
            tool: Tool::Pen,
            color: CRAYONS[0].1,
            size: SIZES[1].1,
            sketch: Sketch::default(),
            anchor: None,
            area: None,
            toast: None,
            said: 0,
            retired: Vec::new(),
        }
    }

    /// Closes the overlay, and frees the pictures its window was drawing.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for picture in self.edited.iter().chain([&self.full]) {
            // Nothing to do if the window never drew it.
            let _ = window.drop_image(picture.image.clone());
        }
        let this = cx.entity_id();
        let open = &mut cx.default_global::<Surfaces>().overlay.open;
        if open.as_ref().is_some_and(|(_, editor)| editor.entity_id() == this) {
            *open = None;
        }
        window.remove_window();
    }

    /// Where the picture is in the window right now.
    fn sheet(&self, window: &Window) -> Sheet {
        let viewport = window.viewport_size();
        let viewport = (f32::from(viewport.width), f32::from(viewport.height));
        let whole = Sheet::whole(viewport, self.full.width);
        match &self.edited {
            Some(picture) => Sheet::editing(viewport, picture.width, picture.height, whole.zoom),
            None => whole,
        }
    }

    /// Back to the frozen full screen, waiting for an area; the drawings go.
    fn start_select(&mut self, cx: &mut Context<Self>) {
        if let Some(picture) = self.edited.take()
            && !Arc::ptr_eq(&picture.image, &self.full.image)
        {
            self.retired.push(picture.image);
        }
        self.sketch = Sketch::default();
        (self.area, self.anchor) = (None, None);
        cx.notify();
    }

    /// Crops to `area` (`None` keeps the whole screen) and opens the editor on it.
    fn start_edit(&mut self, area: Option<Area>, cx: &mut Context<Self>) {
        let picture = match area {
            Some(area) => Picture::new(ink::crop(&self.full.rgba, self.full.width, area), area.w, area.h),
            None => Some(self.full.clone()),
        };
        (self.area, self.anchor) = (None, None);
        // An area that can't be cropped leaves the screen waiting for another.
        if let Some(picture) = picture {
            self.sketch = Sketch::default();
            self.edited = Some(picture);
        }
        cx.notify();
    }

    /// Shows a message for a moment.
    fn say(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.said += 1;
        let id = self.said;
        self.toast = Some((text.into(), id));
        cx.notify();
        cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(TOAST).await;
            let _ = editor.update(cx, |editor, cx| {
                if editor.toast.as_ref().is_some_and(|(_, shown)| *shown == id) {
                    editor.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The edited picture with its drawings painted in, made off the main thread.
    fn composed(&self, cx: &mut Context<Self>) -> Option<gpui_kit::Task<(Vec<u8>, u32, u32)>> {
        let picture = self.edited.clone()?;
        let strokes = self.sketch.strokes().to_vec();
        Some(cx.background_spawn(async move {
            let mut rgba = picture.rgba.as_ref().clone();
            ink::composite(&mut rgba, picture.width, picture.height, &strokes);
            (rgba, picture.width, picture.height)
        }))
    }

    /// Puts the picture with its drawings on the clipboard, says so, and closes if the tool is set to.
    fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(composed) = self.composed(cx) else { return };
        let ain = cx.global::<Ain>();
        let (services, close) = (Arc::clone(&ain.services), ain.settings.flag("screenshot", "closeAfterCopy", true));
        let copying = cx.background_spawn(async move {
            let (rgba, width, height) = composed.await;
            let (width, height) = (width as usize, height as usize);
            checked_image(width, height, &rgba).map_err(|e| e.to_string())?;
            // Another app may be holding the clipboard: this can wait.
            services.clipboard.copy_image(width, height, rgba).map_err(|e| e.to_string())
        });
        cx.spawn_in(window, async move |editor, cx| {
            let copied = copying.await;
            let said = editor.update(cx, |editor, cx| match &copied {
                Ok(()) => editor.say(format!("Copied — paste it anywhere with {}+V", command_key()), cx),
                Err(e) => editor.say(format!("Couldn't copy: {e}"), cx),
            });
            if said.is_ok() && copied.is_ok() && close {
                cx.background_executor().timer(CLOSE_AFTER_COPY).await;
                let _ = editor.update_in(cx, |editor, window, cx| editor.close(window, cx));
            }
        })
        .detach();
    }

    /// Saves the picture with its drawings as a PNG named after the time, and says where it went.
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(composed) = self.composed(cx) else { return };
        let services = Arc::clone(&cx.global::<Ain>().services);
        let name = ink::file_name(jiff::Zoned::now().datetime());
        let saving = cx.background_spawn(async move {
            let (rgba, width, height) = composed.await;
            let file = ink::png(&rgba, width, height)?;
            capture::save_png(&services.core, &file, Some(&name)).map_err(|e| e.to_string())
        });
        cx.spawn(async move |editor, cx| {
            let saved = saving.await;
            let _ = editor.update(cx, |editor, cx| match saved {
                Ok(path) => editor.say(format!("Saved to {}", path.display()), cx),
                Err(e) => editor.say(format!("Couldn't save: {e}"), cx),
            });
        })
        .detach();
    }

    fn act(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        match ask {
            Ask::Copy => self.copy(window, cx),
            Ask::Save => self.save(cx),
            Ask::Undo => self.sketch.undo(),
            Ask::Reselect => self.start_select(cx),
            Ask::Close => self.close(window, cx),
            Ask::Tool(tool) => self.tool = tool,
            Ask::Color(color) => self.color = color,
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let (key, command) = (keystroke.key.as_str(), keystroke.modifiers.control || keystroke.modifiers.platform);
        if self.edited.is_some() {
            let Some(ask) = asked(key, command) else { return };
            self.act(ask, window, cx);
        } else {
            match key {
                "enter" => self.start_edit(None, cx),
                // Esc first drops the area being dragged, then closes the tool.
                "escape" if self.anchor.is_some() => {
                    (self.area, self.anchor) = (None, None);
                    cx.notify();
                }
                "escape" => self.close(window, cx),
                _ => return,
            }
        }
        cx.stop_propagation();
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let sheet = self.sheet(window);
        let at = (f32::from(event.position.x), f32::from(event.position.y));
        let spot = sheet.to_image(at);
        if self.edited.is_none() {
            self.anchor = Some(spot);
            self.area = Some(ink::rect_from(spot, spot, self.full.width, self.full.height));
        } else if sheet.contains(at) {
            // The backdrop isn't the picture. The width is kept in image pixels, so a stroke is
            // as wide on screen whatever the zoom.
            let width = self.size * sheet.zoom * if self.tool == Tool::Marker { MARKER_SCALE } else { 1.0 };
            self.sketch.begin(self.tool, self.color, width, spot);
        } else {
            return;
        }
        cx.notify();
    }

    fn drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.anchor.is_none() && !self.sketch.is_drawing() {
            return;
        }
        // The button went up where the window couldn't see it: the pointer was lost, and what
        // it was doing is dropped.
        if event.pressed_button != Some(MouseButton::Left) {
            (self.area, self.anchor) = (None, None);
            self.sketch.cancel();
            return cx.notify();
        }
        let spot = self.sheet(window).to_image((f32::from(event.position.x), f32::from(event.position.y)));
        match self.anchor {
            Some(anchor) => self.area = Some(ink::rect_from(anchor, spot, self.full.width, self.full.height)),
            None => self.sketch.extend(spot, event.modifiers.shift),
        }
        cx.notify();
    }

    fn release(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.lift(cx);
    }

    /// The end of a drag: releasing the selection opens the editor on it, releasing a stroke keeps it.
    fn lift(&mut self, cx: &mut Context<Self>) {
        if self.edited.is_none() && self.anchor.is_some() {
            self.start_edit(ink::chosen_area(self.area), cx);
        } else {
            self.sketch.finish();
            cx.notify();
        }
    }

    /// The frozen screen while an area is chosen: dimmed but for the area, which shows its size.
    fn choosing(&self, sheet: Sheet) -> Vec<AnyElement> {
        let dim = || div().absolute().bg(hsla(0.0, 0.0, 0.0, 0.45));
        let Some(area) = self.area.filter(|area| area.w >= MIN_FRAME && area.h >= MIN_FRAME) else {
            return vec![dim().top_0().left_0().size_full().into_any_element()];
        };
        let on_screen = |pixels: u32| pixels as f32 / sheet.zoom;
        let (x, y, w, h) = (on_screen(area.x), on_screen(area.y), on_screen(area.w), on_screen(area.h));
        let frame = div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).border_1().border_color(white());
        let label = div()
            .absolute()
            .left(px(x))
            .top(px(y + h + 6.0))
            .px(px(7.0))
            .py(px(2.0))
            .rounded(px(6.0))
            .bg(hsla(0.0, 0.0, 0.0, 0.75))
            .text_size(px(11.0))
            .child(SharedString::from(format!("{} × {}", area.w, area.h)));
        vec![
            dim().top_0().left_0().w_full().h(px(y)).into_any_element(),
            dim().top(px(y + h)).left_0().w_full().bottom_0().into_any_element(),
            dim().top(px(y)).left_0().w(px(x)).h(px(h)).into_any_element(),
            dim().top(px(y)).left(px(x + w)).right_0().h(px(h)).into_any_element(),
            frame.into_any_element(),
            label.into_any_element(),
        ]
    }

    fn toolbar(&self, look: &Look, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let separator = || div().flex_none().w(px(1.0)).h(px(20.0)).mx(px(4.0)).bg(hsla(0.0, 0.0, 1.0, 0.1));
        let tools = Tool::ALL.into_iter().map(|tool| {
            let (markup, name, key) = tool_face(tool);
            bar_button(key, markup, name, self.tool == tool)
                .on_click(cx.listener(move |editor, _, window, cx| editor.act(Ask::Tool(tool), window, cx)))
        });
        let swatches = CRAYONS.into_iter().enumerate().map(|(index, (name, crayon))| {
            let chosen = self.color == crayon;
            // The chosen crayon wears a ring of its own color, a gap away.
            let ring = |spread: f32, color: Hsla| BoxShadow {
                color,
                offset: point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(spread),
                inset: false,
            };
            div()
                .id(("crayon", index))
                .flex_none()
                .size(px(22.0))
                .mx(px(2.0))
                .rounded_full()
                .cursor_pointer()
                .bg(rgb(crayon))
                .border_1()
                .border_color(hsla(0.0, 0.0, 1.0, 0.25))
                .when(chosen, |swatch| swatch.shadow(vec![ring(4.0, rgb(crayon).into()), ring(2.0, rgb(PANEL).into())]))
                .tooltip_show_delay(crate::ui::TIP_DELAY)
                .tooltip(crate::ui::Tip::new(name).key((index + 1).to_string()).build())
                .on_click(cx.listener(move |editor, _, window, cx| editor.act(Ask::Color(crayon), window, cx)))
        });
        let sizes = SIZES.into_iter().enumerate().map(|(index, (name, width))| {
            let dot = div().size(px(width + 2.0)).rounded_full().bg(rgb(if self.size == width { FG } else { MUTED }));
            div()
                .id(("size", index))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(30.0))
                .h(px(34.0))
                .rounded(px(10.0))
                .cursor_pointer()
                .hover(|size| size.bg(hsla(0.0, 0.0, 1.0, 0.08)))
                .tooltip_show_delay(crate::ui::TIP_DELAY)
                .tooltip(crate::ui::Tip::new(name).build())
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.size = width;
                    cx.notify();
                }))
                .child(dot)
        });
        let ask = |ask: Ask| {
            cx.listener(move |editor: &mut Self, _: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                editor.act(ask, window, cx)
            })
        };
        let command = command_key();
        let lighter = mix(0xffffff, look.palette.accent, 0.2);
        let copy = div()
            .id("copy")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .h(px(34.0))
            .px(px(14.0))
            .rounded(px(10.0))
            .cursor_pointer()
            .bg(look.accent)
            .text_color(look.on_accent)
            .font_weight(FontWeight::SEMIBOLD)
            .hover(move |copy| copy.bg(lighter))
            .tooltip_show_delay(crate::ui::TIP_DELAY)
            .tooltip(crate::ui::Tip::new("Copy").key(format!("{command}+C")).build())
            .on_click(ask(Ask::Copy))
            .child(ui::icon(COPY).size(px(16.0)).text_color(look.on_accent))
            .child("Copy");
        let bar = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .p(px(6.0))
            .rounded(px(16.0))
            .bg(ui::faded(PANEL, 0.92))
            .border_1()
            .border_color(hsla(0.0, 0.0, 1.0, 0.08))
            .shadow(vec![BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.6),
                offset: point(px(0.0), px(12.0)),
                blur_radius: px(24.0),
                spread_radius: px(-10.0),
                inset: false,
            }])
            .children(tools)
            .child(separator())
            .children(swatches)
            .child(separator())
            .children(sizes)
            .child(separator())
            .child(bar_button("undo", UNDO, format!("Undo ({command}+Z)"), false).on_click(ask(Ask::Undo)))
            .child(bar_button("clear", CLEAR, "Clear drawings", false).on_click(cx.listener(|editor, _, _, cx| {
                editor.sketch.clear();
                cx.notify();
            })))
            .child(bar_button("reselect", RESELECT, "New selection (N)", false).on_click(ask(Ask::Reselect)))
            .child(separator())
            .child(copy)
            .child(bar_button("save", SAVE, format!("Save as PNG ({command}+S)"), false).on_click(ask(Ask::Save)))
            .child(bar_button("close", CLOSE, "Close (Esc)", false).on_click(ask(Ask::Close)));
        floating().top(px(18.0)).child(bar)
    }
}

/// A row across the window that centers what floats over the picture.
fn floating() -> Div {
    div().absolute().left_0().w_full().flex().justify_center()
}

/// A dark rounded label floating over the picture: the hint, a message.
fn pill(text: impl Into<SharedString>) -> Div {
    div()
        .px(px(16.0))
        .py(px(9.0))
        .rounded(px(12.0))
        .bg(ui::faded(PANEL, 0.92))
        .border_1()
        .border_color(hsla(0.0, 0.0, 1.0, 0.08))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

/// A square icon button of the toolbar, lit while `pressed`. It says what it does under the pointer.
fn bar_button(id: &'static str, markup: &'static str, label: impl Into<SharedString>, pressed: bool) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(34.0))
        .rounded(px(10.0))
        .cursor_pointer()
        .group(id)
        .map(
            |button| {
                if pressed { button.bg(hsla(0.0, 0.0, 1.0, 0.14)) } else { button.hover(|button| button.bg(hsla(0.0, 0.0, 1.0, 0.08))) }
            },
        )
        .tooltip_show_delay(crate::ui::TIP_DELAY)
        .tooltip(crate::ui::Tip::new(label.clone()).build())
        // An icon takes no color from the button around it: it is given its own, and lights
        // up with the button.
        .child(
            ui::icon(markup)
                .size(px(16.0))
                .text_color(rgb(if pressed { FG } else { MUTED }))
                .group_hover(id, |icon| icon.text_color(rgb(FG))),
        )
}

/// Draws a stroke of the picture on screen: `origin` is the picture's corner in the window, and
/// one screen pixel holds `zoom` of the picture's.
fn paint_stroke(window: &mut Window, origin: Point<Pixels>, zoom: f32, stroke: &Stroke) {
    let at = |(x, y): ink::Point| point(origin.x + px(x / zoom), origin.y + px(y / zoom));
    let mut ink: Hsla = rgb(stroke.color).into();
    ink.a = stroke.tool.alpha();
    match ink::trace(stroke) {
        Trace::Dot { center, radius } => {
            let (center, radius) = (at(center), px(radius / zoom));
            let bounds = Bounds::new(point(center.x - radius, center.y - radius), size(radius * 2.0, radius * 2.0));
            window.paint_quad(fill(bounds, ink).corner_radii(radius));
        }
        Trace::Line(segments) => {
            let pen = StrokeOptions {
                line_width: stroke.width / zoom,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            let mut path = PathBuilder::stroke(px(pen.line_width)).with_style(PathStyle::Stroke(pen));
            for segment in segments {
                match segment {
                    Segment::Move(to) => path.move_to(at(to)),
                    Segment::Line(to) => path.line_to(at(to)),
                    Segment::Quad { ctrl, to } => path.curve_to(at(to), at(ctrl)),
                    Segment::Cubic { ctrl1, ctrl2, to } => path.cubic_bezier_to(at(to), at(ctrl1), at(ctrl2)),
                    Segment::Close => path.close(),
                }
            }
            // A shape that is still a point has no outline to draw.
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        }
    }
}

/// The drawings, over the picture they are made on.
fn ink_layer(strokes: Vec<Stroke>, zoom: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _: &mut App| {
            for stroke in &strokes {
                paint_stroke(window, bounds.origin, zoom, stroke);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.retired.drain(..) {
            // Nothing to do if the window no longer holds it.
            let _ = window.drop_image(image);
        }
        let look = Look::of(cx);
        let sheet = self.sheet(window);
        let root = div()
            .id("capture")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(black())
            .text_color(rgb(FG))
            .text_size(px(13.0))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_move(cx.listener(Self::drag))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release));
        let root = match &self.edited {
            None => root
                .cursor(CursorStyle::Crosshair)
                .child(img(self.full.image.clone()).absolute().top_0().left_0().size_full())
                .children(self.choosing(sheet))
                // A thin frame says "this is a capture, not your live screen".
                .child(div().absolute().top_0().left_0().size_full().border_2().border_color(ui::faded(look.palette.accent, 0.7)))
                .child(floating().top(px(22.0)).child(pill("Drag to capture an area · Click for the whole screen · Esc to cancel"))),
            Some(picture) => {
                let shadows = vec![
                    BoxShadow {
                        color: hsla(0.0, 0.0, 0.0, 0.7),
                        offset: point(px(0.0), px(24.0)),
                        blur_radius: px(44.0),
                        spread_radius: px(-16.0),
                        inset: false,
                    },
                    BoxShadow {
                        color: hsla(0.0, 0.0, 1.0, 0.1),
                        offset: point(px(0.0), px(0.0)),
                        blur_radius: px(0.0),
                        spread_radius: px(1.0),
                        inset: false,
                    },
                ];
                let page = div()
                    .id("picture")
                    .absolute()
                    .left(px(sheet.x))
                    .top(px(sheet.y))
                    .w(px(sheet.w))
                    .h(px(sheet.h))
                    .cursor(CursorStyle::Crosshair)
                    .shadow(shadows)
                    .child(img(picture.image.clone()).absolute().top_0().left_0().size_full())
                    // Strokes stop at the picture's edge, as they will in the file.
                    .child(
                        div().absolute().top_0().left_0().size_full().overflow_hidden().child(ink_layer(self.sketch.visible(), sheet.zoom)),
                    );
                let backdrop = linear_gradient(180.0, linear_color_stop(color(0x1b1f2a), 0.0), linear_color_stop(color(0x0b0c10), 0.7));
                root.child(div().absolute().top_0().left_0().size_full().bg(backdrop)).child(page).child(self.toolbar(&look, cx))
            }
        };
        let toast = self
            .toast
            .as_ref()
            .map(|(text, _)| floating().bottom(px(28.0)).child(pill(text.clone()).max_w(px(sheet_width(window) * 0.7)).truncate()));
        root.children(toast)
    }
}

fn sheet_width(window: &Window) -> f32 {
    f32::from(window.viewport_size().width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_pick_tools_and_digits_pick_colors() {
        let tools = ["h", "r", "o", "p"].map(|key| asked(key, false));
        assert_eq!(tools, [Tool::Marker, Tool::Rect, Tool::Ellipse, Tool::Pen].map(|tool| Some(Ask::Tool(tool))));
        assert_eq!(asked("3", false), Some(Ask::Color(0xffcc00)));
        assert_eq!(asked("8", false), Some(Ask::Color(0x1c1c1e)));
        // Where the digits are under Shift, the key alone picks the same color.
        assert_eq!(asked("&", false), Some(Ask::Color(CRAYONS[0].1)));
        assert_eq!(asked("n", false), Some(Ask::Reselect));
        assert_eq!(asked("escape", false), Some(Ask::Close));
    }

    #[test]
    fn copies_saves_and_undoes_with_the_command_key() {
        assert_eq!([asked("c", true), asked("s", true), asked("z", true)], [Some(Ask::Copy), Some(Ask::Save), Some(Ask::Undo)]);
    }

    #[test]
    fn leaves_other_keys_and_letters_with_the_command_key_to_the_system() {
        assert_eq!(asked("q", false), None);
        // There are eight crayons.
        assert_eq!(asked("9", false), None);
        assert_eq!(asked("p", true), None);
        assert_eq!(asked("2", true), None);
        assert_eq!(asked("c", false), None);
        assert_eq!(asked("enter", false), None);
    }

    #[test]
    fn every_tool_has_its_own_key_and_name() {
        let keys: Vec<_> = Tool::ALL.into_iter().map(|tool| tool_face(tool).2).collect();
        assert_eq!(keys, ["p", "h", "r", "o"]);
        assert!(Tool::ALL.into_iter().all(|tool| tool_face(tool).1.to_lowercase().contains(&format!("({})", tool_face(tool).2))));
    }
}
