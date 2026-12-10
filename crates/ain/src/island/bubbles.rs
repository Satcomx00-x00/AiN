//! Notifications on the island: the dot left of the pill's glances while some are unseen, the
//! notification the pill itself shows in place of its glances, and the bubbles under or beside it.

use ain_core::notifications::{Card, Side};
use gpui_kit::{
    AnyElement, App, Bounds, Entity, FontWeight, Hsla, IntoElement, ParentElement, Pixels, SharedString, Styled, Window, div, point, px,
    size as extent,
};

use crate::{
    geometry::{Size, size},
    notices::{self, CARD_WIDTH, Stage, card_height, now_ms, pose},
};

/// Room between the pill and its bubbles, and between two bubbles.
const AWAY: f32 = 10.0;
const BETWEEN: f32 = 8.0;
/// The window's width with room for a bubble on each side of the widest folded pill, ears included.
const WIDEST: f32 = 784.0 + 2.0 * (AWAY + CARD_WIDTH);

/// The island's window with room for bubbles beside the pill, as far as the screen is wide.
pub fn canvas(base: Size, screen_width: Option<f32>) -> Size {
    let room = screen_width.map_or(WIDEST, |screen| WIDEST.min(screen));
    size(base.width.max(room), base.height)
}

/// Where each bubble goes in the window, newest first, from its top left: under the pill, or
/// beside it and level with it. Where the window has no room beside a wide pill, they go under it,
/// on that side.
pub fn places(heights: &[f32], side: Side, canvas: Size, pill: Size, ear: f32) -> Vec<(f32, f32)> {
    let under = pill.height + AWAY;
    let center = canvas.width / 2.0;
    let (left, top) = match side {
        Side::Center => ((canvas.width - CARD_WIDTH) / 2.0, under),
        Side::Left => {
            let left = center - pill.width / 2.0 - ear - AWAY - CARD_WIDTH;
            if left >= 0.0 { (left, 0.0) } else { (0.0, under) }
        }
        Side::Right => {
            let left = center + pill.width / 2.0 + ear + AWAY;
            if left + CARD_WIDTH <= canvas.width { (left, 0.0) } else { (canvas.width - CARD_WIDTH, under) }
        }
    };
    let mut next = top;
    heights
        .iter()
        .map(|height| {
            let place = (left, next);
            next += height + BETWEEN;
            place
        })
        .collect()
}

/// The bubbles as drawn now, and what the window needs to know of them.
pub struct Bubbles {
    /// Laid over the whole window.
    pub layer: AnyElement,
    /// Which notification each part of the window that takes the pointer belongs to, and that part.
    pub ids: Vec<String>,
    pub areas: Vec<Bounds<Pixels>>,
}

/// Draws the bubbles around a folded pill of `pill` size with `ear`-wide ears. `follows_pointer`:
/// the window says itself when the pointer is on a bubble.
pub fn bubbles(stage: &Entity<Stage>, canvas: Size, pill: Size, ear: f32, follows_pointer: bool, window: &Window, cx: &App) -> Bubbles {
    let now = now_ms();
    let display = stage.read(cx).display();
    let cards: Vec<&Card> = display.bubbles().collect();
    if Stage::moving(cards.iter().copied(), now) {
        window.request_animation_frame();
    }
    let heights: Vec<f32> = cards.iter().map(|card| card_height(card)).collect();
    let places = places(&heights, display.side(), canvas, pill, ear);
    let (mut ids, mut areas) = (Vec::new(), Vec::new());
    let mut layer = div().absolute().top(px(0.0)).left(px(0.0)).w(px(canvas.width)).h(px(canvas.height));
    for ((card, height), (left, top)) in cards.into_iter().zip(heights).zip(places) {
        let pose = pose(card, now);
        layer = layer.child(div().absolute().left(px(left + pose.dx)).top(px(top + pose.dy)).opacity(pose.opacity).child(notices::card(
            card,
            now,
            follows_pointer,
            stage,
            cx,
        )));
        // On its way out it no longer takes the pointer.
        if card.leaving.is_none() {
            ids.push(card.notification.id.clone());
            areas.push(Bounds::new(point(px(left), px(top)), extent(px(CARD_WIDTH), px(height))));
        }
    }
    Bubbles { layer: layer.into_any_element(), ids, areas }
}

/// How the pill's own text is drawn.
#[derive(Clone, Copy)]
pub struct Type {
    /// The pill size's content scale, and its text's.
    pub scale: f32,
    pub text: f32,
    pub fg: Hsla,
    pub muted: Hsla,
    pub track: Hsla,
}

/// The notification the pill shows in place of its glances, `width` × `height` like the folded
/// row: its icon, its title, then its text; `None` when it shows none.
pub fn inline(stage: &Entity<Stage>, width: f32, height: f32, look: Type, window: &Window, cx: &App) -> Option<AnyElement> {
    let display = stage.read(cx).display();
    let inline = display.inline()?;
    let n = &inline.notification;
    // It fades in over the animation's length.
    let length = display.settings().speed.ms().max(1) as f32;
    let shown = (now_ms().saturating_sub(inline.since) as f32 / length).clamp(0.0, 1.0);
    if shown < 1.0 {
        window.request_animation_frame();
    }
    let row = div()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .flex()
        .items_center()
        .gap(px(10.0 * look.scale))
        .pl(px(height / 3.0))
        .pr(px(height / 2.0))
        .overflow_hidden()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(13.0 * look.text))
        .opacity(shown)
        .child(
            div()
                .size(px(22.0 * look.scale))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(look.track)
                .child(notices::icon(&n.icon).size(px(14.0 * look.text)).text_color(look.fg)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .overflow_hidden()
                .child(div().flex_shrink_0().max_w_full().truncate().child(SharedString::from(n.title.clone())))
                .children((!n.body.is_empty()).then(|| {
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(look.muted)
                        .child(SharedString::from(n.body.clone()))
                })),
        );
    Some(row.into_any_element())
}

/// Whether the dot shows: something is unseen, and the pill isn't busy showing a notification itself.
pub fn dotted(stage: &Entity<Stage>, cx: &App) -> bool {
    let stage = stage.read(cx);
    stage.unseen() > 0 && !stage.display().wide()
}

/// The unseen dot, left of the glances of a folded row `height` tall, with a slow ripple spreading
/// from it for a while after something new came; `None` when nothing is unseen.
pub fn dot(stage: &Entity<Stage>, height: f32, look: Type, window: &Window, cx: &App) -> Option<AnyElement> {
    if !dotted(stage, cx) {
        return None;
    }
    let across = 6.0 * look.scale;
    let (center_x, center_y) = (height / 2.0 + across / 2.0, height / 2.0);
    let ring =
        |across: f32| div().absolute().left(px(center_x - across / 2.0)).top(px(center_y - across / 2.0)).size(px(across)).rounded_full();
    let waves = stage.read(cx).ripple(now_ms());
    if waves.is_some() {
        window.request_animation_frame();
    }
    let rings = waves.into_iter().flatten().map(|wave| {
        let mut edge = look.fg;
        edge.a = 0.7 * (1.0 - wave);
        ring(across * (1.0 + 2.2 * wave)).border_1().border_color(edge)
    });
    Some(div().absolute().top(px(0.0)).left(px(0.0)).children(rings).child(ring(across).bg(look.fg)).into_any_element())
}

/// How far the glances step right to make room for the dot.
pub fn dot_room(height: f32, scale: f32) -> f32 {
    height / 2.0 + 14.0 * scale
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = size(1404.0, 404.0);
    const PILL: Size = size(200.0, 32.0);

    #[test]
    fn bubbles_stack_under_the_pill_newest_nearest_it() {
        assert_eq!(places(&[54.0, 43.0, 100.0], Side::Center, WINDOW, PILL, 10.0), [(552.0, 42.0), (552.0, 104.0), (552.0, 155.0)]);
        assert!(places(&[], Side::Center, WINDOW, PILL, 10.0).is_empty());
    }

    #[test]
    fn bubbles_beside_the_pill_are_level_with_it_past_its_ear() {
        assert_eq!(places(&[54.0, 54.0], Side::Left, WINDOW, PILL, 10.0), [(282.0, 0.0), (282.0, 62.0)]);
        assert_eq!(places(&[54.0], Side::Right, WINDOW, PILL, 10.0), [(822.0, 0.0)]);
        // The widest pill at the largest size still has its room.
        assert_eq!(places(&[54.0], Side::Left, WINDOW, size(756.0, 44.0), 14.0), [(0.0, 0.0)]);
        assert_eq!(places(&[54.0], Side::Right, WINDOW, size(756.0, 44.0), 14.0), [(1104.0, 0.0)]);
    }

    #[test]
    fn without_room_beside_the_pill_they_go_under_it_on_that_side() {
        let narrow = size(840.0, 404.0);
        assert_eq!(places(&[54.0], Side::Left, narrow, size(296.0, 32.0), 10.0), [(0.0, 42.0)]);
        assert_eq!(places(&[54.0], Side::Right, narrow, size(296.0, 32.0), 10.0), [(540.0, 42.0)]);
        assert_eq!(places(&[54.0], Side::Left, narrow, PILL, 10.0), [(0.0, 0.0)]);
    }

    #[test]
    fn the_window_makes_room_for_bubbles_as_far_as_the_screen_is_wide() {
        let base = size(840.0, 404.0);
        assert_eq!(canvas(base, Some(1920.0)), size(1404.0, 404.0));
        assert_eq!(canvas(base, Some(1280.0)), size(1280.0, 404.0));
        assert_eq!(canvas(base, Some(800.0)), base);
        assert_eq!(canvas(base, None), size(1404.0, 404.0));
    }

    #[test]
    fn the_glances_make_room_for_the_dot() {
        assert_eq!(dot_room(32.0, 1.0), 30.0);
        assert_eq!(dot_room(20.0, 0.625), 18.75);
    }
}
