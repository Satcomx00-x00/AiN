//! The capture overlay: a picture of the screen under the pointer, shown over that whole screen so
//! it looks frozen, for the screenshot editor to choose an area of and draw on. A new window for
//! each capture: it is closed, not kept, since it holds the screen's pixels. A capture that failed
//! shows why instead, in a small window where the popup goes.

use std::{rc::Rc, sync::Arc, time::Duration};

use ain_core::capture::{self, Capture};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Bounds, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Pixels, PlatformDisplay, Render, RenderImage, SharedString, Styled, WeakEntity, Window, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, base::Root, black, div, px,
};
use image::{Frame, RgbaImage};

use super::{Surfaces, editor::Editor, native};
use crate::ui::{Look, faded};

/// Lets the system take a visible overlay off the screen before the next capture.
const GONE: Duration = Duration::from_millis(150);

/// The overlay's window, while there is one.
#[derive(Default)]
pub struct State {
    pub open: Option<(AnyWindowHandle, WeakEntity<Editor>)>,
    /// A capture is on its way: another one would only show the first one's overlay.
    capturing: bool,
}

/// An image with its pixels both ways: as captured, to crop and paint on, and as GPUI draws them.
#[derive(Clone)]
pub struct Picture {
    /// Red, green, blue, alpha.
    pub rgba: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub image: Arc<RenderImage>,
}

impl Picture {
    /// `None` when the pixels are not a `width`×`height` image, or there are none.
    pub fn new(rgba: Vec<u8>, width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        // GPUI draws from blue, green, red, alpha.
        let mut shown = RgbaImage::from_raw(width, height, rgba.clone())?;
        for pixel in shown.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Some(Self { rgba: Arc::new(rgba), width, height, image: Arc::new(RenderImage::new(vec![Frame::new(shown)])) })
    }
}

/// How many of a capture's pixels make one of a screen's, if the capture (`origin`, `size`, in
/// physical pixels) is of that screen (`x`, `y`, `width`, `height` as GPUI counts them).
pub fn scale_on(screen: (f32, f32, f32, f32), origin: (i32, i32), size: (u32, u32)) -> Option<f32> {
    if screen.2 <= 0.0 {
        return None;
    }
    let scale = size.0 as f32 / screen.2;
    let near = |logical: f32, physical: f32| (logical * scale - physical).abs() <= 1.0;
    (near(screen.0, origin.0 as f32) && near(screen.1, origin.1 as f32) && near(screen.3, size.1 as f32)).then_some(scale)
}

fn rectangle(bounds: Bounds<Pixels>) -> (f32, f32, f32, f32) {
    (f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.size.width), f32::from(bounds.size.height))
}

/// The screen a capture was taken of; failing to tell, the main one.
fn display_of(cx: &App, origin: (i32, i32), size: (u32, u32)) -> Option<Rc<dyn PlatformDisplay>> {
    let displays = cx.displays();
    let taken = displays.iter().find(|display| scale_on(rectangle(display.bounds()), origin, size).is_some()).cloned();
    taken.or_else(|| cx.primary_display()).or_else(|| displays.into_iter().next())
}

/// Captures the screen under the pointer, then covers it with the editor on that capture.
pub fn capture(cx: &mut App, command: &str) {
    let surfaces = cx.default_global::<Surfaces>();
    if surfaces.overlay.capturing {
        return;
    }
    surfaces.overlay.capturing = true;
    let (previous, open) = (surfaces.previous.clone(), surfaces.overlay.open.take());
    let at = native::pointer(cx);
    // An overlay still up would be in the picture: it goes first.
    let was_up = open.is_some_and(|(window, editor)| {
        window.update(cx, |_, window, cx| editor.update(cx, |editor, cx| editor.close(window, cx)).is_ok()).unwrap_or(false)
    });
    if !was_up {
        previous.remember();
    }
    let command = command.to_string();
    cx.spawn(async move |cx| {
        if was_up {
            cx.background_executor().timer(GONE).await;
        }
        // Grabbing a screen and turning its pixels around takes a while: off the main thread.
        let shot = cx
            .background_spawn(async move {
                let Capture { origin, size, rgba } = capture::capture_or_explain(at.0, at.1)?;
                let picture = Picture::new(rgba, size.0, size.1).ok_or("the capture is empty")?;
                Ok::<_, String>((origin, picture))
            })
            .await;
        cx.update(|cx| {
            cx.default_global::<Surfaces>().overlay.capturing = false;
            match shot {
                Ok((origin, picture)) => open_on(cx, origin, picture),
                // A failed capture says why (on Wayland, often a screenshot permission declined).
                Err(why) => {
                    eprintln!("ain: {command}: {why}");
                    explain(cx, why);
                }
            }
        });
    })
    .detach();
}

/// Opens the editor on `picture` over the screen it was taken of, at `origin` of the desktop.
fn open_on(cx: &mut App, origin: (i32, i32), picture: Picture) {
    let size = (picture.width, picture.height);
    let display = display_of(cx, origin, size);
    let options = WindowOptions {
        titlebar: None,
        focus: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Opaque,
        display_id: display.as_ref().map(|display| display.id()),
        window_bounds: display.map(|display| WindowBounds::Windowed(display.bounds())),
        app_id: Some("dev.satcom.ain".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        // Exactly over the screen, whatever frame the system gives the window.
        native::cover(window, origin, size);
        let editor = cx.new(|cx| Editor::new(picture, window, cx));
        cx.default_global::<Surfaces>().overlay.open = Some((window.window_handle(), editor.downgrade()));
        window.activate_window();
        native::focus(window);
        // The library's root is what its tooltips need around them.
        cx.new(|cx| Root::new(editor, window, cx).bg(black()))
    });
    cx.spawn(async move |_| {
        if let Err(e) = opened.await {
            eprintln!("ain: couldn't open the capture overlay: {e}");
        }
    })
    .detach();
}

/// The size of the window that says why a capture failed.
const PROBLEM: (f32, f32) = (460.0, 132.0);

/// Why there is no capture to edit, in place of the editor: any key or click closes it.
struct Problem {
    why: SharedString,
    focus: FocusHandle,
}

impl Render for Problem {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, _: &KeyDownEvent, window, _| window.remove_window()))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, window, _| window.remove_window()))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(8.0))
            .px(px(22.0))
            .rounded(px(16.0))
            .border_1()
            .border_color(faded(look.palette.fg, 0.10))
            .bg(crate::ui::color(look.palette.bg))
            .text_color(look.fg)
            .font_family(".SystemUIFont")
            .text_size(px(13.5))
            .child(self.why.clone())
            .child(div().text_size(px(11.5)).text_color(look.muted).child("Esc to close"))
    }
}

/// Says why the capture failed, where the popup goes on the screen under the pointer.
fn explain(cx: &mut App, why: String) {
    let options = WindowOptions {
        titlebar: None,
        focus: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        window_bounds: Some(WindowBounds::Windowed(native::popup_bounds(cx, PROBLEM.0, PROBLEM.1))),
        app_id: Some("dev.satcom.ain".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        native::bare(window);
        native::place_popup(window, PROBLEM.0, PROBLEM.1);
        let problem = cx.new(|cx| {
            // Looking elsewhere closes it, as it does the popup; only once it had the focus.
            let mut was_active = false;
            cx.observe_window_activation(window, move |_, window, _| {
                if window.is_window_active() {
                    was_active = true;
                } else if std::mem::take(&mut was_active) {
                    window.remove_window();
                }
            })
            .detach();
            Problem { why: why.into(), focus: cx.focus_handle() }
        });
        let focus = problem.read(cx).focus.clone();
        window.focus(&focus, cx);
        window.activate_window();
        native::focus(window);
        problem
    });
    cx.spawn(async move |_| {
        if let Err(e) = opened.await {
            eprintln!("ain: couldn't say why the capture failed: {e}");
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_screen_a_capture_was_taken_of() {
        // A plain screen, then one at 150%: GPUI counts both its place and its size in logical pixels.
        assert_eq!(scale_on((0.0, 0.0, 1920.0, 1080.0), (0, 0), (1920, 1080)), Some(1.0));
        assert_eq!(scale_on((1280.0, 0.0, 1706.6666, 960.0), (1920, 0), (2560, 1440)), Some(2560.0 / 1706.6666));
        assert_eq!(scale_on((-1920.0, 100.0, 1920.0, 1080.0), (-1920, 100), (1920, 1080)), Some(1.0));
        // Another screen of the same size, a screen of another shape, a screen without a size.
        assert_eq!(scale_on((0.0, 0.0, 1920.0, 1080.0), (1920, 0), (1920, 1080)), None);
        assert_eq!(scale_on((0.0, 0.0, 1920.0, 1200.0), (0, 0), (1920, 1080)), None);
        assert_eq!(scale_on((0.0, 0.0, 0.0, 0.0), (0, 0), (1920, 1080)), None);
    }

    #[test]
    fn keeps_a_picture_both_as_captured_and_as_drawn() {
        let picture = Picture::new(vec![1, 2, 3, 255, 4, 5, 6, 255], 1, 2).expect("a picture");
        assert_eq!((picture.width, picture.height, picture.rgba.as_slice()), (1, 2, &[1, 2, 3, 255, 4, 5, 6, 255][..]));
        // Drawn from blue, green, red, alpha.
        assert_eq!(picture.image.as_bytes(0), Some(&[3, 2, 1, 255, 6, 5, 4, 255][..]));
        // Pixels that don't match the size, or no pixels at all, are no picture.
        assert!(Picture::new(vec![1, 2, 3, 255], 2, 2).is_none());
        assert!(Picture::new(Vec::new(), 0, 2).is_none());
    }
}
