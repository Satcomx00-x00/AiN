//! The window that shows notifications as toasts, stacked in a corner of the screen the island is
//! on (newest nearest the screen's edge), above the taskbar. It never takes the focus, so a toast
//! can't steal what the user is typing, and only its cards take the pointer. Made the first time a
//! toast shows; where a window can be hidden it is kept for the next one.

use ain_core::{
    notifications::{Card, Corner},
    toasts,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Bounds, Context, Entity, IntoElement, ParentElement, Pixels, Render, Styled, Subscription, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, point, px, size,
};

use super::{Surfaces, native};
use crate::{
    island::Parts,
    notices::{self, CARD_WIDTH, Stage, card_height, now_ms, pose},
};

/// Room around the toasts, for their shadow, and between two of them.
const GUTTER: f32 = 12.0;
const GAP: f32 = 10.0;
const WIDTH: f32 = CARD_WIDTH + 2.0 * GUTTER;
/// The window's height where it can't follow its toasts: room for the most there can be, with
/// every button they may have.
const TALLEST: f32 = 5.0 * 100.0 + 4.0 * GAP + 2.0 * GUTTER;

/// The toast window, while there is one.
#[derive(Default)]
pub struct State {
    window: Option<AnyWindowHandle>,
    /// Asked for; the system hasn't shown it yet.
    opening: bool,
    /// The corner and the height it was last given.
    placed: Option<(Corner, f32)>,
    _stage: Option<Subscription>,
}

/// How tall a stack of toasts this tall is, with the room around it; nothing without any.
pub fn stack_height(heights: &[f32]) -> f32 {
    if heights.is_empty() {
        return 0.0;
    }
    heights.iter().sum::<f32>() + GAP * (heights.len() - 1) as f32 + 2.0 * GUTTER
}

/// Where each toast starts from the top of a window `window` tall: stacked from the top, or from
/// the bottom in a bottom corner.
pub fn tops(heights: &[f32], bottom: bool, window: f32) -> Vec<f32> {
    let mut next = if bottom { (window - stack_height(heights)).max(0.0) + GUTTER } else { GUTTER };
    heights
        .iter()
        .map(|height| {
            let top = next;
            next += height + GAP;
            top
        })
        .collect()
}

/// The height the window takes for toasts `stack` tall.
fn room(stack: f32) -> f32 {
    if cfg!(windows) { stack } else { TALLEST }
}

/// The work area of the screen the island is on, as GPUI counts it: left, top, width, height.
fn work_area(cx: &App) -> Option<(f32, f32, f32, f32)> {
    let (left, top, width, height) = match crate::screens::place(cx) {
        // GPUI counts a screen in its own logical pixels.
        Some(place) => {
            let logical = |device: f32| device / place.scale.max(0.1);
            (logical(place.work.0 as f32), logical(place.work.1 as f32), logical(place.work.2 as f32), logical(place.work.3 as f32))
        }
        None => {
            let area = cx.primary_display()?.visible_bounds();
            (f32::from(area.origin.x), f32::from(area.origin.y), f32::from(area.size.width), f32::from(area.size.height))
        }
    };
    // An unmanaged X11 window would cover the desktop's top panel: it starts under it, as the island does.
    #[cfg(target_os = "linux")]
    let panel = crate::island::top_inset(Some(width));
    #[cfg(not(target_os = "linux"))]
    let panel = 0.0;
    Some((left, top + panel, width, height - panel))
}

/// Where the window opens, `height` tall, in `corner`.
fn bounds(cx: &App, corner: Corner, height: f32) -> Bounds<Pixels> {
    let placed = work_area(cx).and_then(|(left, top, width, tall)| {
        toasts::place(
            (left.round() as i32, top.round() as i32),
            (width as u32, tall as u32),
            1.0,
            corner,
            f64::from(WIDTH),
            f64::from(height),
        )
    });
    let (position, extent) = placed.map_or(((0, 0), (WIDTH as u32, height as u32)), |placed| (placed.position, placed.size));
    Bounds::new(point(px(position.0 as f32), px(position.1 as f32)), size(px(extent.0 as f32), px(extent.1 as f32)))
}

/// Sizes the window to `height` and puts it in `corner`, to the pixel, where the system lets a
/// window be moved; then shows it.
fn place(window: &mut Window, cx: &App, corner: Corner, height: f32) {
    let Some((left, top, width, tall)) = work_area(cx) else { return };
    let scale = window.scale_factor();
    let device = |logical: f32| (logical * scale).round();
    let placed = toasts::place(
        (device(left) as i32, device(top) as i32),
        (device(width) as u32, device(tall) as u32),
        f64::from(scale),
        corner,
        f64::from(WIDTH),
        f64::from(height),
    );
    if let Some(placed) = placed {
        native::cover(window, placed.position, placed.size);
        native::reveal(window);
    }
}

fn kind(corner: Corner) -> WindowKind {
    os::kind(corner)
}

#[cfg(windows)]
mod os {
    use super::{Corner, WindowKind};

    /// Above every window, without a taskbar button.
    pub fn kind(_: Corner) -> WindowKind {
        WindowKind::PopUp
    }
}

#[cfg(target_os = "linux")]
mod os {
    use gpui_kit::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};

    use ain_core::toasts::MARGIN;

    use super::{Corner, WindowKind, px};

    /// Wayland compositors with layer-shell place windows themselves: there the window is a layer
    /// anchored to the corner. On X11 (GNOME runs the app through XWayland) it is placed as anywhere else.
    pub fn kind(corner: Corner) -> WindowKind {
        if crate::island::x11() {
            return WindowKind::PopUp;
        }
        let margin = px(MARGIN as f32);
        WindowKind::LayerShell(LayerShellOptions {
            namespace: "ain-toasts".into(),
            layer: Layer::Overlay,
            anchor: (if corner.top() { Anchor::TOP } else { Anchor::BOTTOM }) | (if corner.left() { Anchor::LEFT } else { Anchor::RIGHT }),
            exclusive_zone: None,
            exclusive_edge: None,
            margin: Some((margin, margin, margin, margin)),
            keyboard_interactivity: KeyboardInteractivity::None,
        })
    }
}

/// Starts showing notifications as toasts when the user picks that way.
pub fn init(cx: &mut App) {
    let stage = Stage::shared(cx);
    let following = cx.observe(&stage, |stage, cx| sync(&stage, cx));
    cx.default_global::<Surfaces>().toasts._stage = Some(following);
}

/// Shows exactly the toasts the stage holds: the window comes with the first, follows their
/// height, and goes with the last.
fn sync(stage: &Entity<Stage>, cx: &mut App) {
    let display = stage.read(cx).display();
    let heights: Vec<f32> = display.toasts().into_iter().map(card_height).collect();
    let (corner, stack) = (display.settings().corner, stack_height(&heights));
    let state = &mut cx.default_global::<Surfaces>().toasts;
    let (window, placed) = (state.window, state.placed);
    let Some(window) = window else {
        if stack > 0.0 && !state.opening {
            open(cx, stage.clone(), corner, room(stack));
        }
        return;
    };
    if stack == 0.0 {
        if placed.is_some() {
            let hidden = window.update(cx, |_, window, _| native::hide(window) || close(window)).unwrap_or(false);
            let state = &mut cx.default_global::<Surfaces>().toasts;
            state.placed = None;
            if !hidden {
                state.window = None;
            }
        }
        return;
    }
    let wanted = (corner, room(stack));
    if placed == Some(wanted) {
        return;
    }
    // A window the system placed in its corner can't change corners: the next toast gets a new one.
    if cfg!(not(windows)) && placed.is_some_and(|(before, _)| before != corner) {
        let _ = window.update(cx, |_, window, _| window.remove_window());
        cx.default_global::<Surfaces>().toasts.window = None;
        return open(cx, stage.clone(), corner, wanted.1);
    }
    match window.update(cx, |_, window, cx| place(window, cx, wanted.0, wanted.1)) {
        Ok(()) => cx.default_global::<Surfaces>().toasts.placed = Some(wanted),
        // The window is gone (the system closed it): make another.
        Err(_) => {
            cx.default_global::<Surfaces>().toasts.window = None;
            open(cx, stage.clone(), corner, wanted.1);
        }
    }
}

/// Closes a window that can't be hidden; never "hidden".
fn close(window: &mut Window) -> bool {
    window.remove_window();
    false
}

fn open(cx: &mut App, stage: Entity<Stage>, corner: Corner, height: f32) {
    cx.default_global::<Surfaces>().toasts.opening = true;
    let options = WindowOptions {
        titlebar: None,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        kind: kind(corner),
        window_background: WindowBackgroundAppearance::Transparent,
        window_bounds: Some(WindowBounds::Windowed(bounds(cx, corner, height))),
        app_id: Some("dev.satcom.ain".into()),
        // Its cards slide while the window never has the focus: see the island's own options.
        inactive_frame_interval: None,
        ..Default::default()
    };
    let shown = stage.clone();
    let opened = cx.open_window(options, move |window, cx| {
        native::bare(window);
        let view = cx.new(|cx| Toasts::new(shown, window, cx));
        place(window, cx, corner, height);
        let state = &mut cx.default_global::<Surfaces>().toasts;
        (state.window, state.opening, state.placed) = (Some(window.window_handle()), false, Some((corner, height)));
        view
    });
    cx.spawn(async move |cx| {
        match opened.await {
            // More may have come, or gone, while the window was on its way.
            Ok(_) => cx.update(|cx| sync(&stage, cx)),
            Err(e) => {
                eprintln!("ain: couldn't open the toast window: {e}");
                cx.update(|cx| cx.default_global::<Surfaces>().toasts.opening = false);
            }
        }
    })
    .detach();
}

/// The window's view: the stage's toasts, each in its place.
struct Toasts {
    stage: Entity<Stage>,
    /// The parts of the window that take the pointer: its cards. Shared with whoever watches the pointer.
    parts: Parts,
    /// Which notification each part belongs to.
    ids: Vec<String>,
    /// Whether the window was told its parts yet: until then all of it takes the pointer.
    told: bool,
    /// The toast under the pointer, where the window watches the pointer itself.
    held: Option<String>,
    /// Whether the platform says when the pointer is on a toast, rather than the cards themselves.
    follows_pointer: bool,
    _stage: Subscription,
}

impl Toasts {
    fn new(stage: Entity<Stage>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let parts = Parts::default();
        let follows_pointer = Self::watch(&parts, window, cx);
        Self { _stage: cx.observe(&stage, |_, _, cx| cx.notify()), stage, parts, ids: Vec::new(), told: false, held: None, follows_pointer }
    }

    /// Has the platform watch the pointer over the window, where it must; whether it does.
    #[cfg(windows)]
    fn watch(parts: &Parts, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(pointer) = crate::island::watch_parts(window, parts.clone()) else { return false };
        cx.spawn(async move |toasts, cx| {
            while let Ok(at) = pointer.recv().await {
                if toasts.update(cx, |toasts, cx| toasts.over(at, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        true
    }

    #[cfg(not(windows))]
    fn watch(_: &Parts, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }

    /// The pointer came over a toast (by its place among the window's parts) or left them: a
    /// toast's time waits while the pointer is on it.
    #[cfg_attr(not(windows), allow(dead_code, reason = "elsewhere the cards hear the pointer themselves"))]
    fn over(&mut self, at: Option<usize>, cx: &mut Context<Self>) {
        let now = at.and_then(|at| self.ids.get(at).cloned());
        if now == self.held {
            return;
        }
        let before = std::mem::replace(&mut self.held, now.clone());
        self.stage.update(cx, |stage, cx| {
            for (id, held) in before.iter().map(|id| (id, false)).chain(now.iter().map(|id| (id, true))) {
                stage.hold(id, held, cx);
            }
        });
    }

    /// Tells the window which parts of it take the pointer.
    fn take_input(&mut self, window: &mut Window, ids: Vec<String>, areas: Vec<Bounds<Pixels>>) {
        self.ids = ids;
        let mut parts = self.parts.lock().unwrap_or_else(|e| e.into_inner());
        if self.told && *parts == areas {
            return;
        }
        // Told again at the next frame when the window couldn't be: until then it takes every click.
        #[cfg(target_os = "linux")]
        {
            self.told = crate::island::take_input(window, &areas);
            if !self.told {
                window.request_animation_frame();
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = window;
            self.told = true;
        }
        *parts = areas;
    }
}

impl Render for Toasts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = now_ms();
        let stage = self.stage.clone();
        let display = stage.read(cx).display();
        let cards: Vec<&Card> = display.toasts();
        if Stage::moving(cards.iter().copied(), now) {
            window.request_animation_frame();
        }
        let heights: Vec<f32> = cards.iter().map(|card| card_height(card)).collect();
        let tall = f32::from(window.viewport_size().height);
        let tops = tops(&heights, !display.settings().corner.top(), tall);
        let (mut ids, mut areas) = (Vec::new(), Vec::new());
        let mut layer = div().size_full().relative();
        for ((card, height), top) in cards.into_iter().zip(heights).zip(tops) {
            let pose = pose(card, now);
            layer =
                layer.child(div().absolute().left(px(GUTTER + pose.dx)).top(px(top + pose.dy)).opacity(pose.opacity).child(notices::card(
                    card,
                    now,
                    self.follows_pointer,
                    &stage,
                    cx,
                )));
            // On its way out it no longer takes the pointer.
            if card.leaving.is_none() {
                ids.push(card.notification.id.clone());
                areas.push(Bounds::new(point(px(GUTTER), px(top)), size(px(CARD_WIDTH), px(height))));
            }
        }
        self.take_input(window, ids, areas);
        layer.font_family(".SystemUIFont")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_is_as_tall_as_its_toasts_with_room_for_their_shadow() {
        assert_eq!(stack_height(&[]), 0.0);
        assert_eq!(stack_height(&[54.0]), 78.0);
        assert_eq!(stack_height(&[54.0, 43.0, 100.0]), 241.0);
        assert_eq!(stack_height(&[100.0; 5]), TALLEST);
        assert_eq!(WIDTH, 324.0);
    }

    #[test]
    fn toasts_stack_from_the_top_or_from_the_bottom_in_a_bottom_corner() {
        assert_eq!(tops(&[54.0, 43.0], false, 131.0), [12.0, 76.0]);
        // A window as tall as its toasts: the same either way.
        assert_eq!(tops(&[54.0, 43.0], true, 131.0), [12.0, 76.0]);
        // One that can't follow them keeps them against the screen's edge.
        assert_eq!(tops(&[54.0, 43.0], true, TALLEST), [445.0, 509.0]);
        assert_eq!(tops(&[54.0, 43.0], false, TALLEST), [12.0, 76.0]);
        assert!(tops(&[], true, TALLEST).is_empty());
    }
}
