//! The island's wings: while it is open, the room on each side of it holds a widget on a dark,
//! see-through card, the month's calendar on the left and the latest notifications on the right. The
//! text is white; the card is a little lighter over a dark desktop than over a bright one (see
//! `wallpaper`), so the wings read the same on any wallpaper. Both take the pointer over their whole area, which keeps the island
//! open while it is on them: the calendar moves by month and picks a day, a notification does its
//! first action or goes, and everything says what it is when the pointer rests on it.

use std::sync::Arc;

use ain_core::notifications::{Notification, Notifications};
use gpui_kit::{
    AnyElement, AnyView, App, Bounds, BoxShadow, Context, Div, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, hsla, point, prelude::FluentBuilder, px, size as extent,
};
use jiff::{Span, Zoned, civil::Date};

use super::Island;
use crate::{
    geometry::Size,
    locale::Locale,
    motion::{self, ARRIVE, LEAVE},
    notices,
    ui::{TIP_DELAY, Tip},
    widgets::clipboard::ago,
};

/// A wing's width and the height it is given: room for a month of six rows, or four notifications.
pub const WING: f32 = 340.0;
pub const HEIGHT: f32 = 204.0;
/// Between the open island and a wing.
const GAP: f32 = 24.0;
/// What a wing keeps from its own edges.
const PAD: f32 = 18.0;
/// The card's distance from the wing's edge, which leaves room for its shadow, and its corners.
const CARD_INSET: f32 = 6.0;
const CARD_RADIUS: f32 = 20.0;
/// How far a wing travels as it arrives, and how many notifications it lists.
const TRAVEL: f32 = 28.0;
const LISTED: usize = 4;
/// The calendar's rows, and the column of week numbers.
const CELL: f32 = 24.0;
const WEEKS: f32 = 24.0;

/// Where the wings' left edges are in a window `canvas` wide around an island `panel` wide, or
/// `None` where the window has no room for them.
pub fn places(canvas: f32, panel: f32) -> Option<(f32, f32)> {
    let center = canvas / 2.0;
    let (left, right) = (center - panel / 2.0 - GAP - WING, center + panel / 2.0 + GAP);
    (left >= 0.0 && right + WING <= canvas).then_some((left, right))
}

/// What the wings are drawn in: white text on a dark card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    pub fg: Hsla,
    pub muted: Hsla,
    /// The text on what is filled with `fg`: today's mark.
    pub on_fg: Hsla,
    /// How opaque the card behind a wing is, 0–1; none at all with 0.
    pub card: f32,
}

/// The card's opacity over a desktop `brightness` bright (0–1), when it is known: the brighter the
/// desktop, the darker the card has to be for the white text to read on it.
const CARD_OVER_DARK: f32 = 0.52;
const CARD_OVER_BRIGHT: f32 = 0.78;
const CARD_UNKNOWN: f32 = 0.64;

/// The ink for `style` ("auto", "veil" or "none") over a desktop `brightness` bright (0–1), if known.
/// "auto" fits the card to the desktop, "veil" keeps it the same everywhere, "none" leaves it out.
pub fn ink(style: &str, brightness: Option<f32>) -> Ink {
    let white = |card| Ink { fg: hsla(0.0, 0.0, 1.0, 1.0), muted: hsla(0.0, 0.0, 1.0, 0.72), on_fg: hsla(0.6, 0.6, 0.08, 1.0), card };
    match (style, brightness) {
        ("none", _) => white(0.0),
        ("veil", _) => white(CARD_UNKNOWN),
        (_, Some(brightness)) => white(CARD_OVER_DARK + (CARD_OVER_BRIGHT - CARD_OVER_DARK) * brightness.clamp(0.0, 1.0)),
        _ => white(CARD_UNKNOWN),
    }
}

/// A day of the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub date: Date,
    pub number: i8,
    /// In the month shown; the days around it, from the weeks it shares, are dimmed.
    pub in_month: bool,
    pub today: bool,
}

/// A row of the calendar: its ISO week and its seven days.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Week {
    pub iso: i8,
    pub days: [Day; 7],
}

/// The weeks of the month `shown` is in, from the day a week starts on, `today` marked.
pub fn month(shown: Date, today: Date, monday_first: bool) -> Vec<Week> {
    let first = shown.first_of_month();
    let last = shown.last_of_month();
    let behind = if monday_first { first.weekday().to_monday_zero_offset() } else { first.weekday().to_sunday_zero_offset() };
    let mut start = first.checked_sub(Span::new().days(i64::from(behind))).unwrap_or(first);
    let mut weeks = Vec::new();
    while start <= last && weeks.len() < 6 {
        let day = |at: i64| start.checked_add(Span::new().days(at)).unwrap_or(start);
        // A week that starts on Sunday is the ISO week of its Monday.
        let iso = day(if monday_first { 0 } else { 1 }).iso_week_date().week();
        let days = std::array::from_fn(|at| {
            let date = day(at as i64);
            Day { date, number: date.day(), in_month: date.month() == shown.month() && date.year() == shown.year(), today: date == today }
        });
        weeks.push(Week { iso, days });
        start = day(7);
    }
    weeks
}

/// How the calendar was moved by hand: how many months from this one, and the day picked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Browsing {
    pub months: i32,
    pub picked: Option<Date>,
}

/// The first day of the month `months` away from `today`'s.
pub fn month_away(today: Date, months: i32) -> Date {
    let first = today.first_of_month();
    first.checked_add(Span::new().months(i64::from(months))).unwrap_or(first)
}

/// How far a day is from today, in words: "today", "in 12 days", "3 days ago".
pub fn away(days: i32) -> String {
    match days {
        0 => "today".into(),
        1 => "tomorrow".into(),
        -1 => "yesterday".into(),
        2.. => format!("in {days} days"),
        _ => format!("{} days ago", -days),
    }
}

/// What a wing is drawn from: the time, the notifications, the option choices.
pub struct Content<'a> {
    pub now: &'a Zoned,
    pub locale: Locale,
    pub history: &'a [Notification],
    pub center: Arc<Notifications>,
    pub calendar: bool,
    pub feed: bool,
    pub ink: Ink,
    pub browsing: Browsing,
}

/// The wings as drawn now, and the parts of the window that take the pointer.
pub struct Wings {
    /// Laid over the whole window.
    pub layer: AnyElement,
    pub areas: Vec<Bounds<Pixels>>,
}

/// Draws the wings for a window `canvas` big around an island `panel` wide, arriving or leaving
/// (`up` is 1 or 0). Nothing where there is no room, or nothing to put. Each takes the pointer
/// over its whole area, and the gap between it and the island, so that moving from one to the
/// other never leaves the island's own ground.
pub fn wings(canvas: Size, panel: f32, up: f32, follows_pointer: bool, content: &Content, cx: &mut Context<Island>) -> Wings {
    let mut layer = div().absolute().top(px(0.0)).left(px(0.0)).w(px(canvas.width)).h(px(canvas.height));
    let mut areas = Vec::new();
    let Some((left, right)) = places(canvas.width, panel) else {
        return Wings { layer: layer.into_any_element(), areas };
    };
    let config = if up > 0.0 { ARRIVE } else { LEAVE };
    if content.calendar {
        let wing = motion::present(wing(calendar(content, cx), content.ink), "wing:calendar", up, config, (TRAVEL, 0.0));
        layer = layer.child(boxed("wing-calendar", left, wing, follows_pointer, cx));
        if up > 0.0 {
            areas.push(Bounds::new(point(px(left), px(0.0)), extent(px(WING + GAP), px(HEIGHT))));
        }
    }
    if content.feed {
        let wing = motion::present(wing(feed(content), content.ink), "wing:feed", up, config, (-TRAVEL, 0.0));
        layer = layer.child(boxed("wing-feed", right, wing, follows_pointer, cx));
        if up > 0.0 {
            areas.push(Bounds::new(point(px(right - GAP), px(0.0)), extent(px(WING + GAP), px(HEIGHT))));
        }
    }
    Wings { layer: layer.into_any_element(), areas }
}

/// A wing's place in the window. Where the window hears the pointer itself (`follows_pointer`), it
/// says when the pointer is on the wing; elsewhere the platform's own watcher does.
fn boxed(id: &'static str, left: f32, wing: impl IntoElement, follows_pointer: bool, cx: &mut Context<Island>) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .left(px(left))
        .top(px(0.0))
        .w(px(WING))
        .h(px(HEIGHT))
        .when(follows_pointer, |wing| wing.on_hover(cx.listener(|island, over: &bool, _, cx| island.over_wing(*over, cx))))
        .child(wing)
}

/// A wing's frame: a dark, see-through card with a thin edge, and a soft shadow that lifts it off the
/// desktop. The content keeps to its padding, over the card.
fn wing(content: Div, ink: Ink) -> Div {
    let shadow = BoxShadow {
        color: hsla(0.62, 0.3, 0.02, 0.4 * ink.card),
        offset: point(px(0.0), px(8.0)),
        blur_radius: px(28.0),
        spread_radius: px(0.0),
        inset: false,
    };
    div()
        .size_full()
        .p(px(PAD))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .text_color(ink.fg)
        .text_size(px(12.5))
        .when(ink.card > 0.0, |wing| {
            wing.child(
                div()
                    .absolute()
                    .inset(px(CARD_INSET))
                    .rounded(px(CARD_RADIUS))
                    .bg(hsla(0.62, 0.28, 0.05, ink.card))
                    .border_1()
                    .border_color(hsla(0.0, 0.0, 1.0, 0.09))
                    .shadow(vec![shadow]),
            )
        })
        .child(content)
}

/// A hint that shows when the pointer rests on an element.
fn hint(tip: Tip) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    tip.build()
}

/// A small round button with a glyph, for the month's arrows.
fn arrow(id: &'static str, glyph: &'static str, label: &'static str, ink: Ink) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(22.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(px(14.0))
        .text_color(ink.muted)
        .cursor_pointer()
        .hover({
            let (fg, hover) = (ink.fg, Hsla { a: 0.16, ..ink.fg });
            move |button| button.text_color(fg).bg(hover)
        })
        .tooltip_show_delay(TIP_DELAY)
        .tooltip(hint(Tip::new(label)))
        .child(glyph)
}

/// The month: its name and year (a click goes back to this month), arrows to move by a month, the
/// days' initials, and a row for each week. Today is a filled disc; a day clicked is ringed and says
/// how far it is; each day says its date when the pointer rests on it.
fn calendar(content: &Content, cx: &mut Context<Island>) -> Div {
    let (ink, locale) = (content.ink, content.locale);
    let today = content.now.date();
    let shown = month_away(today, content.browsing.months);
    let monday_first = locale.weeks_start_on_monday();
    let weeks = month(shown, today, monday_first);
    let zone = content.now.time_zone().clone();
    let hover = Hsla { a: 0.16, ..ink.fg };
    let gutter = |text: SharedString| {
        div().w(px(WEEKS)).flex_none().h(px(CELL)).flex().items_center().text_size(px(10.0)).text_color(ink.muted).child(text)
    };
    let initials = div().flex().h(px(18.0)).child(gutter("".into())).children(locale.day_initials().into_iter().map(|initial| {
        div().flex_1().flex().items_center().justify_center().text_size(px(10.0)).text_color(ink.muted).child(SharedString::from(initial))
    }));
    let rows = weeks.into_iter().map(|week| {
        let days = week.days.into_iter().map(|day| {
            let picked = content.browsing.picked == Some(day.date);
            let number = SharedString::from(day.number.to_string());
            let zoned = day.date.to_zoned(zone.clone()).unwrap_or_else(|_| content.now.clone());
            let apart = today.until(day.date).map_or(0, |span| span.get_days());
            let tip = Tip::new(locale.long_date(&zoned))
                .detail(format!("Week {} · {}", day.date.iso_week_date().week(), away(apart)))
                .action(if picked { "Click to let go" } else { "Click to pick" });
            let date = day.date;
            let mark = div()
                .size(px(CELL - 2.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .border_1()
                .border_color(if picked { ink.fg } else { gpui_kit::transparent_black() })
                .when(day.today, |mark| mark.bg(ink.fg).text_color(ink.on_fg).font_weight(FontWeight::BOLD))
                .when(!day.today, |mark| mark.text_color(if day.in_month { ink.fg } else { ink.muted }))
                .child(number);
            div()
                .id(("day", usize::from(date.month().unsigned_abs()) * 40 + usize::from(date.day().unsigned_abs())))
                .flex_1()
                .h(px(CELL))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .cursor_pointer()
                .hover(move |cell| cell.bg(hover))
                .tooltip_show_delay(TIP_DELAY)
                .tooltip(hint(tip))
                .on_click(cx.listener(move |island, _, _, cx| island.wing_pick(date, cx)))
                .child(mark)
        });
        div().flex().child(gutter(if monday_first { week.iso.to_string().into() } else { "".into() })).children(days)
    });
    let name = div()
        .id("month")
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .when(content.browsing.months != 0, |name| {
            name.cursor_pointer()
                .tooltip_show_delay(TIP_DELAY)
                .tooltip(hint(Tip::new("Back to this month").detail("Leaves the month you moved to.")))
                .on_click(cx.listener(|island, _, _, cx| island.wing_home(cx)))
        })
        .child(SharedString::from(locale.month_year(&shown.to_zoned(zone.clone()).unwrap_or_else(|_| content.now.clone()))));
    let note = content.browsing.picked.map(|picked| today.until(picked).map_or(0, |span| span.get_days())).map(away);
    let heading = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .h(px(22.0))
        .child(name)
        .child(div().flex_1().text_size(px(12.0)).text_color(ink.muted).child(SharedString::from(note.unwrap_or_default())))
        .child(arrow("month-back", "‹", "Previous month", ink).on_click(cx.listener(|island, _, _, cx| island.wing_browse(-1, cx))))
        .child(arrow("month-next", "›", "Next month", ink).on_click(cx.listener(|island, _, _, cx| island.wing_browse(1, cx))));
    div().flex().flex_col().child(heading).child(div().flex().flex_col().mt(px(4.0)).child(initials).children(rows))
}

fn heading(title: impl Into<SharedString>, note: impl Into<SharedString>, ink: Ink) -> Div {
    div()
        .flex()
        .items_baseline()
        .gap(px(8.0))
        .h(px(22.0))
        .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
        .child(div().text_size(px(12.0)).text_color(ink.muted).child(note.into()))
}

/// How long ago, for a hint: "now", "5m ago".
fn since(ms: u64) -> String {
    match ago(ms).as_str() {
        "now" => "now".into(),
        short => format!("{short} ago"),
    }
}

/// What pressing a notification does, in words: its first button, or taking it away.
fn press_of(n: &Notification) -> String {
    n.actions.first().map_or_else(|| "Dismiss".to_string(), |action| action.label.clone())
}

/// The latest notifications, newest first, with their time. Pressing one does its first button's
/// action, or dismisses it where it has none; a cross on its right dismisses it, and a button clears them all.
/// Each says all of itself when the pointer rests on it.
fn feed(content: &Content) -> Div {
    let ink = content.ink;
    let hover = Hsla { a: 0.14, ..ink.fg };
    let unseen = content.history.iter().filter(|n| !n.seen).count();
    let note = if unseen > 0 { format!("{unseen} new") } else { String::new() };
    let center = Arc::clone(&content.center);
    let clear = (!content.history.is_empty()).then(|| {
        div()
            .id("wing-clear")
            .ml_auto()
            .px(px(8.0))
            .h(px(20.0))
            .flex()
            .items_center()
            .rounded(px(10.0))
            .border_1()
            .border_color(ink.muted)
            .text_size(px(11.0))
            .text_color(ink.muted)
            .cursor_pointer()
            .hover({
                let fg = ink.fg;
                move |button| button.text_color(fg).border_color(fg)
            })
            .tooltip_show_delay(TIP_DELAY)
            .tooltip(hint(Tip::new("Clear all").detail("Removes every notification from the history.")))
            .child("Clear all")
            .on_click(move |_, _, _| center.clear())
    });
    let now = notices::now_ms();
    let rows: Vec<AnyElement> = content
        .history
        .iter()
        .take(LISTED)
        .enumerate()
        .map(|(at, n)| {
            // The further down, the fainter: the list fades out instead of ending.
            let faded = [1.0, 1.0, 0.82, 0.55][at.min(3)];
            let text = if n.body.is_empty() { n.source.label.clone() } else { n.body.clone() };
            let (id, first) = (n.id.clone(), n.actions.first().map(|action| action.id.clone()));
            let (for_row, for_cross) = (Arc::clone(&content.center), Arc::clone(&content.center));
            let tip = Tip::new(n.title.clone())
                .detail(n.body.clone())
                .footer(format!("{} · {}", n.source.label, since(now.saturating_sub(n.at))))
                .action(format!("Click: {}", press_of(n)));
            let group = SharedString::from(format!("note-{at}"));
            let cross_id = id.clone();
            div()
                .id(("note", at))
                .group(group.clone())
                .flex()
                .items_start()
                .gap(px(10.0))
                .h(px(34.0))
                .px(px(6.0))
                .mx(px(-6.0))
                .rounded(px(8.0))
                .opacity(faded)
                .cursor_pointer()
                .hover(move |row| row.bg(hover))
                .tooltip_show_delay(TIP_DELAY)
                .tooltip(hint(tip))
                .on_click(move |_, _, _| match &first {
                    Some(action) => for_row.act(&id, action),
                    None => for_row.remove(&id),
                })
                .child(
                    div()
                        .size(px(26.0))
                        .mt(px(4.0))
                        .flex_none()
                        .rounded(px(8.0))
                        .bg(Hsla { a: 0.2, ..ink.fg })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(notices::icon(&n.icon).size(px(14.0)).text_color(ink.fg)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pt(px(2.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(SharedString::from(n.title.clone())),
                        )
                        .child(div().truncate().text_color(ink.muted).child(SharedString::from(text))),
                )
                .child(
                    div()
                        .flex_none()
                        .pt(px(4.0))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(div().text_size(px(11.0)).text_color(ink.muted).child(SharedString::from(ago(now.saturating_sub(n.at)))))
                        // Seen only while the pointer is on the notification; it keeps its place so nothing moves.
                        .child(
                            div()
                                .id(("note-cross", at))
                                .occlude()
                                .size(px(18.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .text_size(px(12.0))
                                .text_color(ink.fg)
                                .invisible()
                                .group_hover(group, |cross| cross.visible())
                                .hover(move |cross| cross.bg(Hsla { a: 0.22, ..ink.fg }))
                                .tooltip_show_delay(TIP_DELAY)
                                .tooltip(hint(Tip::new("Dismiss")))
                                .on_click(move |_, _, _| for_cross.remove(&cross_id))
                                .child("✕"),
                        ),
                )
                .into_any_element()
        })
        .collect();
    let body = if rows.is_empty() {
        div().flex_1().flex().items_center().justify_center().text_color(ink.muted).child("Nothing new").into_any_element()
    } else {
        div().flex().flex_col().gap(px(9.0)).mt(px(4.0)).children(rows).into_any_element()
    };
    div().flex().flex_col().child(heading("Notifications", note, ink).children(clear)).child(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> Date {
        text.parse().unwrap()
    }

    fn numbers(week: &Week) -> Vec<i8> {
        week.days.iter().map(|day| day.number).collect()
    }

    #[test]
    fn lays_the_month_out_from_the_day_a_week_starts_on() {
        let weeks = month(date("2026-12-13"), date("2026-12-13"), true);
        assert_eq!(weeks.len(), 5);
        assert_eq!(numbers(&weeks[0]), [30, 1, 2, 3, 4, 5, 6]);
        assert_eq!(numbers(&weeks[4]), [28, 29, 30, 31, 1, 2, 3]);
        assert_eq!(weeks.iter().map(|week| week.iso).collect::<Vec<_>>(), [49, 50, 51, 52, 53]);
        assert!(!weeks[0].days[0].in_month && weeks[0].days[1].in_month && !weeks[4].days[6].in_month);
        let sunday_first = month(date("2026-12-13"), date("2026-12-13"), false);
        assert_eq!(numbers(&sunday_first[0]), [29, 30, 1, 2, 3, 4, 5]);
        // A week that starts on Sunday has the number of its Monday.
        assert_eq!(sunday_first[0].iso, 49);
    }

    #[test]
    fn marks_today_once_and_only_in_its_month() {
        let weeks = month(date("2026-12-13"), date("2026-12-13"), true);
        let today: Vec<_> = weeks.iter().flat_map(|week| week.days).filter(|day| day.today).collect();
        assert_eq!(today.len(), 1);
        assert_eq!((today[0].number, today[0].in_month), (13, true));
        assert_eq!(weeks[1].days[6].number, 13);
    }

    #[test]
    fn a_month_takes_four_to_six_rows() {
        assert_eq!(month(date("2027-02-10"), date("2026-12-13"), true).len(), 4);
        assert_eq!(month(date("2026-08-10"), date("2026-12-13"), true).len(), 6);
        assert!((1..=12).all(|m| (4..=6).contains(&month(date(&format!("2026-{m:02}-15")), date("2026-12-13"), true).len())));
    }

    #[test]
    fn finds_room_for_the_wings_only_where_the_window_has_it() {
        // A full-size window around the open island: a wing each side, clear of it and of the edges.
        let (left, right) = places(1404.0, 420.0).expect("room");
        assert_eq!((left + WING + GAP, right - GAP), (702.0 - 210.0, 702.0 + 210.0));
        assert!(left >= 0.0 && right + WING <= 1404.0);
        // The window of a narrow screen has none, nor does one around a wider panel.
        assert_eq!(places(840.0, 420.0), None);
        assert_eq!(places(1404.0, 900.0), None);
    }

    #[test]
    fn moves_by_whole_months_and_says_how_far_a_day_is() {
        let today = date("2026-12-13");
        assert_eq!(month_away(today, 0), date("2026-12-01"));
        assert_eq!(month_away(today, 1), date("2027-01-01"));
        assert_eq!(month_away(today, -12), date("2025-12-01"));
        assert_eq!(month_away(today, -1), date("2026-11-01"));
        assert_eq!([away(0), away(1), away(-1), away(12), away(-3)], ["today", "tomorrow", "yesterday", "in 12 days", "3 days ago"]);
    }

    #[test]
    fn the_month_shown_can_be_another_and_today_is_only_marked_in_its_own() {
        let january = month(date("2027-01-01"), date("2026-12-13"), true);
        assert!(january.iter().flat_map(|week| week.days).all(|day| !day.today));
        // January 2027 starts on a Friday: the week before it shows December's last days, dimmed.
        assert_eq!(numbers(&january[0]), [28, 29, 30, 31, 1, 2, 3]);
        assert!(!january[0].days[0].in_month && january[0].days[4].in_month);
        // December's own days around it are of another month, though the number is the same.
        let december = month(date("2026-12-01"), date("2026-12-13"), true);
        assert!(!december[4].days[4].in_month && december[4].days[4].number == 1);
    }

    #[test]
    fn draws_white_text_on_a_card_that_follows_the_desktop() {
        let card = |style, brightness| ink(style, brightness).card;
        assert!(ink("auto", Some(0.9)).fg.l > 0.9, "white over a bright desktop too: the card is what it reads on");
        assert!(card("auto", Some(0.1)) < card("auto", Some(0.9)), "the brighter the desktop, the darker the card");
        assert!(card("auto", Some(0.0)) > 0.4 && card("auto", Some(1.0)) < 0.85, "dark enough to read on, never black");
        assert_eq!(card("auto", None), CARD_UNKNOWN);
        // The other choices don't look at the desktop.
        assert_eq!(card("veil", Some(0.9)), CARD_UNKNOWN);
        assert_eq!(card("none", Some(0.9)), 0.0);
    }
}
