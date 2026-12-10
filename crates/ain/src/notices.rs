//! Notifications on screen: the stage every window draws from (what shows now, and for how long)
//! and the card a notification is drawn as, the same in a bubble by the pill and in a corner toast.

use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use ain_core::notifications::{Card, Display, Edge, HistoryChanged, Motion, NoticeEvent, Notification, Notifications, Urgency};
use gpui_kit::{
    App, AppContext, BoxShadow, Context, Div, ElementId, Entity, FontWeight, Global, Hsla, InteractiveElement, ParentElement, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Svg, Task, div, hsla, point, prelude::FluentBuilder, px, relative, svg,
};

use crate::{
    app::Ain,
    motion::{Bezier, EASE_OUT, SPRING},
    theme::Palette,
    ui::{self, color, faded, mix},
    widget::follow,
};

const CLOSE: &str = r#"<path d="M4 4l8 8M12 4l-8 8"/>"#;

/// Width of a card, in a bubble or a toast.
pub const CARD_WIDTH: f32 = 300.0;
/// How round a card's corners are.
const CARD_RADIUS: f32 = 16.0;
/// How long the dot on the pill ripples once something new is unseen, in ms; then it rests.
pub const RIPPLE_MS: u64 = 9600;

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// What shows now, for every window that draws notifications: the island (the pill's own, the
/// bubbles, the unseen dot) and the corner toasts. It hears the notification center, times each
/// notification out, and tells the center what the user did.
pub struct Stage {
    center: Arc<Notifications>,
    display: Display,
    unseen: usize,
    /// When the unseen count last rose: the dot ripples for a while from then.
    unseen_since: u64,
    /// Wakes the stage when the next notification's time is up.
    timer: Option<Task<()>>,
}

struct Shared(Entity<Stage>);
impl Global for Shared {}

impl Stage {
    /// The one stage, made the first time a window asks for it.
    pub fn shared(cx: &mut App) -> Entity<Self> {
        if let Some(Shared(stage)) = cx.try_global::<Shared>() {
            return stage.clone();
        }
        let stage = cx.new(Self::new);
        cx.set_global(Shared(stage.clone()));
        stage
    }

    fn new(cx: &mut Context<Self>) -> Self {
        let ain = cx.global::<Ain>();
        let (center, settings) = (Arc::clone(&ain.services.notifications), ain.settings.notifications.clone());
        let mut display = Display::default();
        display.configure(settings, now_ms());
        follow(cx, |stage, event: NoticeEvent, cx| {
            let over = stage.display.handle(&event, now_ms());
            stage.settle(over, cx);
        });
        follow(cx, |stage, HistoryChanged(history): HistoryChanged, cx| {
            let unseen = history.iter().filter(|n| !n.seen).count();
            if unseen > stage.unseen {
                stage.unseen_since = now_ms();
            }
            stage.unseen = unseen;
            cx.notify();
        });
        cx.observe_global::<Ain>(|stage, cx| {
            let settings = cx.global::<Ain>().settings.notifications.clone();
            if settings != *stage.display.settings() {
                stage.display.configure(settings, now_ms());
                stage.settle(Vec::new(), cx);
            }
        })
        .detach();
        Self { unseen: center.unseen(), center, display, unseen_since: 0, timer: None }
    }

    /// Tells the center whose time is up, waits for the next one, and has the windows redraw.
    fn settle(&mut self, over: Vec<String>, cx: &mut Context<Self>) {
        for id in over {
            self.center.expire(&id);
        }
        self.timer = self.display.next_deadline().map(|at| {
            cx.spawn(async move |stage, cx| {
                cx.background_executor().timer(Duration::from_millis(at.saturating_sub(now_ms()) + 1)).await;
                let _ = stage.update(cx, |stage, cx| {
                    let over = stage.display.advance(now_ms());
                    stage.settle(over, cx);
                });
            })
        });
        cx.notify();
    }

    pub fn display(&self) -> &Display {
        &self.display
    }

    /// How many notifications the user hasn't seen.
    pub fn unseen(&self) -> usize {
        self.unseen
    }

    /// How far the dot's ripple is, 0–1, twice over (the second wave half a turn behind); `None`
    /// once it rests.
    pub fn ripple(&self, now: u64) -> Option<[f32; 2]> {
        let since = now.saturating_sub(self.unseen_since);
        (self.unseen > 0 && since < RIPPLE_MS).then(|| [0, 1600].map(|delay| ((since + delay) % 3200) as f32 / 3200.0))
    }

    /// The island opened or folded: what the pill was showing is seen.
    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if let Some(id) = self.display.set_open(open) {
            self.center.close(&id);
        }
        cx.notify();
    }

    /// The pointer came on a card or left it: its time waits meanwhile.
    pub fn hold(&mut self, id: &str, held: bool, cx: &mut Context<Self>) {
        self.display.hold(id, held, now_ms());
        self.settle(Vec::new(), cx);
    }

    pub fn close(&self, id: &str) {
        self.center.close(id);
    }

    pub fn act(&self, id: &str, action: &str) {
        self.center.act(id, action);
    }

    /// Whether a window showing `cards` has to draw the next frame: one is coming, going, or
    /// counting its time down on its bar.
    pub fn moving<'a>(cards: impl IntoIterator<Item = &'a Card>, now: u64) -> bool {
        cards.into_iter().any(|card| {
            let arriving = card.motion != Motion::None && now < card.entered + card.speed;
            arriving || card.leaving.is_some() || (card.bar && card.countdown.deadline().is_some())
        })
    }
}

/// A 16×16 stroke icon from markup that came with a notification.
pub fn icon(markup: &str) -> Svg {
    svg().path(SharedString::from(format!("{}{markup}", ui::INLINE))).size(px(14.0)).flex_none()
}

/// The text size a card is drawn at, and the height of one of its lines.
fn type_of(card: &Card) -> (f32, f32) {
    let size = if card.large_text { 14.5 } else { 12.5 };
    (size, size * 1.35)
}

/// The actions a card shows as buttons: none when the user turned them off.
fn buttons(card: &Card) -> &[ain_core::notifications::NoticeAction] {
    if card.actions { &card.notification.actions } else { &[] }
}

/// How tall a card is: its title over its text beside its icon, or its column of buttons when
/// that is taller. Known before it is drawn, so its window can be sized and its place taken.
pub fn card_height(card: &Card) -> f32 {
    let (_, line) = type_of(card);
    let rows = if card.notification.body.is_empty() { line } else { 2.0 * line + 1.0 };
    let main = 17.0 + rows.max(24.0);
    let buttons = buttons(card).len() as f32;
    let column = if buttons > 0.0 { 12.0 + 26.0 * buttons + 4.0 * (buttons - 1.0) } else { 0.0 };
    (main.max(column) + 2.0).ceil()
}

/// When it was posted, as a card says it: "now" for the first minute, then the time of the day.
pub fn posted(at: u64, now: u64) -> String {
    if now.saturating_sub(at) < 60_000 {
        return "now".into();
    }
    crate::locale::time_of(at)
}

/// Who sent it and when, under the title.
pub fn byline(n: &Notification, now: u64) -> String {
    format!("{} · {}", n.source.label, posted(n.at, now))
}

/// How a card is drawn at one instant of its way in or out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub opacity: f32,
    /// How far from its place it is, in px.
    pub dx: f32,
    pub dy: f32,
}

const AT_REST: Pose = Pose { opacity: 1.0, dx: 0.0, dy: 0.0 };
const EASE_IN: Bezier = Bezier(0.42, 0.0, 1.0, 1.0);

/// Where a card stands at `now`: sliding or dropping into place as it comes, fading (or sliding
/// back) as it goes.
pub fn pose(card: &Card, now: u64) -> Pose {
    let part = |since: u64, length: u64| if length == 0 { 1.0 } else { (now.saturating_sub(since) as f32 / length as f32).clamp(0.0, 1.0) };
    let away = |motion: Motion, shown: f32, moved: f32| {
        let (dx, dy) = match (motion, card.from) {
            (Motion::Slide, Edge::Left) => (-40.0, 0.0),
            (Motion::Slide, Edge::Right) => (40.0, 0.0),
            (Motion::Slide, Edge::Top) | (Motion::Drop, _) => (0.0, -14.0),
            (Motion::Pop, _) => (0.0, 4.0),
            _ => (0.0, 0.0),
        };
        Pose { opacity: shown.clamp(0.0, 1.0), dx: dx * (1.0 - moved), dy: dy * (1.0 - moved) }
    };
    if let Some(since) = card.leaving {
        // Out the way it came when it slid in; anything else fades.
        let left = 1.0 - EASE_IN.at(part(since, card.leave_ms()));
        return away(if card.motion == Motion::Slide { Motion::Slide } else { Motion::Fade }, left, left);
    }
    if card.motion == Motion::None {
        return AT_REST;
    }
    let time = part(card.entered, card.speed);
    let easing = if matches!(card.motion, Motion::Pop | Motion::Drop) { SPRING } else { EASE_OUT };
    away(card.motion, EASE_OUT.at(time), easing.at(time))
}

/// A card's colors: the pill's, with its text at three strengths.
struct Tones {
    bg: Hsla,
    fg: Hsla,
    soft: Hsla,
    muted: Hsla,
    line: Hsla,
    hover: Hsla,
    pressed: Hsla,
    bar: Hsla,
}

impl Tones {
    fn of(palette: Palette) -> Self {
        Self {
            bg: color(palette.bg),
            fg: color(palette.fg),
            soft: mix(palette.fg, palette.bg, 0.84),
            muted: mix(palette.fg, palette.bg, 0.72),
            line: faded(palette.fg, 0.09),
            hover: faded(palette.fg, 0.12),
            pressed: faded(palette.fg, 0.20),
            bar: faded(palette.fg, 0.35),
        }
    }
}

/// One notification as a card, `CARD_WIDTH` wide and `card_height` tall: who sent it and when, its
/// title and text on a line each, its actions as buttons, a Close column a sixth of the card wide
/// and as tall as it, and a thin bar along the bottom that empties as its time runs out. Its time
/// waits while the pointer is on it: where the platform doesn't watch the pointer itself
/// (`follows_pointer`), the card says so.
pub fn card(card: &Card, now: u64, follows_pointer: bool, stage: &Entity<Stage>, cx: &App) -> Stateful<Div> {
    let tones = Tones::of(cx.global::<Ain>().palette);
    let n = &card.notification;
    let (size, line) = type_of(card);
    let id = SharedString::from(n.id.clone());

    let head = div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .min_w_0()
        .child(div().flex_shrink_0().max_w_full().truncate().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(n.title.clone())))
        .child(
            div()
                .min_w_0()
                .flex()
                .gap(px(3.0))
                .text_size(px(size * 0.86))
                .text_color(tones.muted)
                .child(div().min_w_0().truncate().child(SharedString::from(byline(n, now))))
                .when(n.urgency == Urgency::Urgent, |by| {
                    by.child(div().flex_none().child("·"))
                        .child(div().flex_none().text_color(tones.fg).font_weight(FontWeight::SEMIBOLD).child("Urgent"))
                }),
        );
    let main = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(10.0))
        .pl(px(12.0))
        .pr(px(8.0))
        .pt(px(8.0))
        .pb(px(9.0))
        .child(
            div()
                .size(px(24.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(tones.hover)
                .child(icon(&n.icon).size(px(13.0)).text_color(tones.fg)),
        )
        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(1.0)).child(head).when(!n.body.is_empty(), |text| {
            text.child(div().truncate().text_color(tones.soft).child(SharedString::from(n.body.clone())))
        }));

    let actions = buttons(card);
    let column = (!actions.is_empty()).then(|| {
        div().flex_none().flex().flex_col().justify_center().gap(px(4.0)).py(px(6.0)).pr(px(8.0)).children(actions.iter().enumerate().map(
            |(at, action)| {
                let (stage, id, action_id, pressed) = (stage.clone(), n.id.clone(), action.id.clone(), tones.pressed);
                div()
                    .id(("action", at))
                    .h(px(26.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(12.0))
                    .rounded(px(13.0))
                    .bg(tones.hover)
                    .text_size(px(size * 0.92))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .hover(move |button| button.bg(pressed))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        stage.read(cx).act(&id, &action_id);
                    })
                    .child(SharedString::from(action.label.clone()))
            },
        ))
    });

    let (closing, closed, hover) = (stage.clone(), n.id.clone(), tones.hover);
    let close = div()
        .id("close")
        .w(px((CARD_WIDTH * 0.17).max(48.0)))
        .h_full()
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.0))
        .border_l_1()
        .border_color(tones.line)
        // The card clips to its box, not to its round corners: the column's highlight rounds its own.
        .rounded_r(px(CARD_RADIUS - 1.0))
        .cursor_pointer()
        .hover(move |close| close.bg(hover))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            closing.read(cx).close(&closed);
        })
        .child(icon(CLOSE).size(px(16.0)).text_color(tones.fg))
        .child(div().text_size(px(10.5)).line_height(px(12.6)).font_weight(FontWeight::SEMIBOLD).child("Close"));

    let left = card.countdown.left(now).filter(|_| card.bar);
    let (held_by, held) = (stage.clone(), n.id.clone());
    div()
        .id(ElementId::Name(id))
        .w(px(CARD_WIDTH))
        .h(px(card_height(card)))
        .flex_none()
        .relative()
        .flex()
        .overflow_hidden()
        .rounded(px(CARD_RADIUS))
        .border_1()
        .border_color(tones.line)
        .bg(tones.bg)
        .text_color(tones.fg)
        .text_size(px(size))
        .line_height(px(line))
        .shadow(vec![BoxShadow {
            color: hsla(0.0, 0.0, 0.0, 0.4),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(14.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .when(!follows_pointer, |card| card.on_hover(move |over, _, cx| held_by.update(cx, |stage, cx| stage.hold(&held, *over, cx))))
        .child(main)
        .children(column)
        .child(close)
        .children(left.map(|left| div().absolute().left(px(0.0)).bottom(px(0.0)).h(px(2.0)).w(relative(left)).bg(tones.bar)))
}

#[cfg(test)]
mod tests {
    use ain_core::notifications::{Center, CenterEvent, Moment, Notice, NotificationSettings, Source};

    use super::*;

    const NOW: u64 = 1_793_188_800_000;

    /// The card a posted notice is drawn as, as a bubble under the pill with these settings.
    fn shown(notice: Notice, change: impl FnOnce(&mut NotificationSettings)) -> Card {
        let mut settings = NotificationSettings::default();
        change(&mut settings);
        let mut center = Center::new(|| Moment { at: NOW, minute: 720 });
        center.configure(settings.clone());
        let mut display = Display::default();
        display.configure(settings, NOW);
        center.post(&Source::new("mail", "Mail", "<path/>"), notice);
        for event in center.take_events() {
            if let CenterEvent::Show(n) = event {
                display.handle(&NoticeEvent::Show(n), NOW);
            }
        }
        display.bubbles().next().cloned().unwrap()
    }

    #[test]
    fn a_card_is_as_tall_as_its_text_or_its_buttons() {
        assert_eq!(card_height(&shown(Notice::new("Hi"), |_| {})), 43.0);
        assert_eq!(card_height(&shown(Notice::new("Hi").body("There"), |_| {})), 54.0);
        assert_eq!(card_height(&shown(Notice::new("Hi").body("There"), |s| s.large_text = true)), 60.0);
        let asking = Notice::new("Call").body("Ada").action("a", "Answer").action("d", "Decline").action("m", "Message");
        assert_eq!(card_height(&shown(asking.clone(), |_| {})), 100.0);
        assert_eq!(card_height(&shown(asking, |s| s.actions = false)), 54.0, "no buttons when the user turned them off");
        assert_eq!(card_height(&shown(Notice::new("Call").action("a", "Answer"), |_| {})), 43.0);
    }

    #[test]
    fn says_who_sent_it_and_when() {
        let card = shown(Notice::new("Hi"), |_| {});
        assert_eq!(byline(&card.notification, NOW + 59_999), "Mail · now");
        let later = byline(&card.notification, NOW + 2 * 3_600_000);
        // As the system writes its times: 24-hour, or 12-hour with its marker.
        let time = later.strip_prefix("Mail · ").unwrap();
        let clock = time.trim_end_matches(" AM").trim_end_matches(" PM");
        assert!(clock.len() == 5 && clock.as_bytes()[2] == b':' && clock.bytes().filter(u8::is_ascii_digit).count() == 4, "{later}");
    }

    #[test]
    fn a_card_drops_into_place_then_rests_and_fades_out() {
        let mut card = shown(Notice::new("Hi"), |_| {});
        assert_eq!((card.motion, card.from, card.speed), (Motion::Drop, Edge::Top, 300));
        let start = pose(&card, NOW);
        assert_eq!((start.opacity, start.dx, start.dy), (0.0, 0.0, -14.0));
        let mid = pose(&card, NOW + 150);
        assert!(mid.opacity > 0.0 && mid.opacity < 1.0 && mid.dy > -14.0);
        assert_eq!(pose(&card, NOW + 300), AT_REST);
        card.leaving = Some(NOW + 1000);
        assert_eq!(pose(&card, NOW + 1000), AT_REST);
        let going = pose(&card, NOW + 1120);
        assert!(going.opacity < 1.0 && going.dy == 0.0, "it fades where it is");
        assert_eq!(pose(&card, NOW + 1240).opacity, 0.0);
    }

    #[test]
    fn a_card_slides_out_of_the_side_it_came_from_and_stays_put_without_animation() {
        let mut beside = shown(Notice::new("Hi"), |s| s.side = ain_core::notifications::Side::Left);
        assert_eq!(pose(&beside, NOW).dx, 40.0);
        beside.leaving = Some(NOW + 1000);
        assert_eq!(pose(&beside, NOW + 1240), Pose { opacity: 0.0, dx: 40.0, dy: 0.0 });
        let mut still = shown(Notice::new("Hi"), |s| s.animation = ain_core::notifications::Animation::None);
        assert_eq!(pose(&still, NOW), AT_REST);
        still.leaving = Some(NOW);
        assert_eq!(pose(&still, NOW), Pose { opacity: 0.0, dx: 0.0, dy: 0.0 });
    }

    #[test]
    fn only_cards_that_move_or_count_down_need_frames() {
        let sticky = shown(Notice::new("Hi"), |s| s.sticky = true);
        assert!(Stage::moving([&sticky], NOW + 100), "still arriving");
        assert!(!Stage::moving([&sticky], NOW + 300));
        let timed = shown(Notice::new("Hi"), |_| {});
        assert!(Stage::moving([&timed], NOW + 300), "its bar empties");
        let plain = shown(Notice::new("Hi"), |s| s.bar = false);
        assert!(!Stage::moving([&plain], NOW + 300));
        let mut going = plain.clone();
        going.leaving = Some(NOW + 400);
        assert!(Stage::moving([&plain, &going], NOW + 450));
    }
}
