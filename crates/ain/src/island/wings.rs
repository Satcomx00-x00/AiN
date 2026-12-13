//! The island's wings: while it is open, the room on each side of it holds a widget with no card
//! behind it, the month's calendar on the left and the latest notifications on the right. The text
//! is white over a dark desktop and dark over a light one (see `wallpaper`), and where that isn't
//! known, white over a soft veil. The calendar takes no click, so the windows under it stay reachable.

use std::sync::Arc;

use ain_core::notifications::{Notification, Notifications};
use gpui_kit::{
    AnyElement, Bounds, BoxShadow, Div, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString,
    StatefulInteractiveElement, Styled, div, hsla, point, prelude::FluentBuilder, px, size as extent,
};
use jiff::{Span, Zoned, civil::Date};

use crate::{
    geometry::Size,
    locale::Locale,
    motion::{self, ARRIVE, LEAVE},
    notices,
    widgets::clipboard::ago,
};

/// A wing's width and the height it is given: room for a month of six rows, or four notifications.
pub const WING: f32 = 340.0;
pub const HEIGHT: f32 = 204.0;
/// Between the open island and a wing.
const GAP: f32 = 24.0;
/// What a wing keeps from its own edges.
const PAD: f32 = 18.0;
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

/// What the text over the desktop is drawn in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    pub fg: Hsla,
    pub muted: Hsla,
    /// The text on what is filled with `fg`: today's mark.
    pub on_fg: Hsla,
    /// A soft dark glow behind the wings, for where the desktop's brightness isn't known or is in between.
    pub veil: bool,
}

/// The ink for `style` ("auto", "veil" or "none") over a desktop `brightness` bright (0–1), if known.
pub fn ink(style: &str, brightness: Option<f32>) -> Ink {
    let white = |veil| Ink { fg: hsla(0.0, 0.0, 1.0, 1.0), muted: hsla(0.0, 0.0, 1.0, 0.72), on_fg: hsla(0.6, 0.6, 0.08, 1.0), veil };
    let dark = Ink { fg: hsla(0.6, 0.6, 0.1, 1.0), muted: hsla(0.6, 0.6, 0.1, 0.68), on_fg: hsla(0.0, 0.0, 1.0, 1.0), veil: false };
    match (style, brightness) {
        ("none", _) => white(false),
        ("veil", _) => white(true),
        // Clearly dark or clearly light: the ink alone says it. In between, or unknown, the veil helps.
        (_, Some(brightness)) if brightness < 0.38 => white(false),
        (_, Some(brightness)) if brightness > 0.62 => dark,
        _ => white(true),
    }
}

/// A day of the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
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

/// The weeks of `today`'s month, from the day a week starts on.
pub fn month(today: Date, monday_first: bool) -> Vec<Week> {
    let first = today.first_of_month();
    let last = today.last_of_month();
    let behind = if monday_first { first.weekday().to_monday_zero_offset() } else { first.weekday().to_sunday_zero_offset() };
    let mut start = first.checked_sub(Span::new().days(i64::from(behind))).unwrap_or(first);
    let mut weeks = Vec::new();
    while start <= last && weeks.len() < 6 {
        let day = |at: i64| start.checked_add(Span::new().days(at)).unwrap_or(start);
        // A week that starts on Sunday is the ISO week of its Monday.
        let iso = day(if monday_first { 0 } else { 1 }).iso_week_date().week();
        let days = std::array::from_fn(|at| {
            let date = day(at as i64);
            Day { number: date.day(), in_month: date.month() == today.month(), today: date == today }
        });
        weeks.push(Week { iso, days });
        start = day(7);
    }
    weeks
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
}

/// The wings as drawn now, and the parts of the window that take the pointer.
pub struct Wings {
    /// Laid over the whole window.
    pub layer: AnyElement,
    pub areas: Vec<Bounds<Pixels>>,
}

/// Draws the wings for a window `canvas` big around an island `panel` wide, arriving or leaving
/// (`up` is 1 or 0). Nothing where there is no room, or nothing to put.
pub fn wings(canvas: Size, panel: f32, up: f32, content: &Content) -> Wings {
    let mut layer = div().absolute().top(px(0.0)).left(px(0.0)).w(px(canvas.width)).h(px(canvas.height));
    let mut areas = Vec::new();
    let Some((left, right)) = places(canvas.width, panel) else {
        return Wings { layer: layer.into_any_element(), areas };
    };
    let config = if up > 0.0 { ARRIVE } else { LEAVE };
    if content.calendar {
        let wing = motion::present(wing(calendar(content), content.ink), "wing:calendar", up, config, (TRAVEL, 0.0));
        layer = layer.child(div().absolute().left(px(left)).top(px(0.0)).w(px(WING)).h(px(HEIGHT)).child(wing));
    }
    if content.feed {
        let wing = motion::present(wing(feed(content), content.ink), "wing:feed", up, config, (-TRAVEL, 0.0));
        layer = layer.child(div().absolute().left(px(right)).top(px(0.0)).w(px(WING)).h(px(HEIGHT)).child(wing));
        // Only while it shows: it holds the one button, and keeps the island open under the pointer.
        if up > 0.0 {
            areas.push(Bounds::new(point(px(right), px(0.0)), extent(px(WING), px(HEIGHT))));
        }
    }
    Wings { layer: layer.into_any_element(), areas }
}

/// A wing's frame: no card, only a soft glow behind the text where it is wanted.
fn wing(content: Div, ink: Ink) -> Div {
    let glow = BoxShadow {
        color: hsla(0.62, 0.3, 0.03, 0.5),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(56.0),
        spread_radius: px(6.0),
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
        .child(
            div()
                .absolute()
                .top(px(16.0))
                .left(px(16.0))
                .right(px(16.0))
                .bottom(px(16.0))
                .rounded(px(24.0))
                .when(ink.veil, |veil| veil.shadow(vec![glow])),
        )
        .child(content)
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

/// The month: its name and year, the days' initials, and a row for each week, today marked.
fn calendar(content: &Content) -> Div {
    let (ink, locale) = (content.ink, content.locale);
    let monday_first = locale.weeks_start_on_monday();
    let weeks = month(content.now.date(), monday_first);
    let cell = |text: SharedString, dim: bool, bold: bool| {
        div()
            .flex_1()
            .h(px(CELL))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .font_weight(if bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
            .text_color(if dim { ink.muted } else { ink.fg })
            .child(text)
    };
    // The ISO week numbers belong where weeks start on Monday.
    let gutter = |text: SharedString| {
        div().w(px(WEEKS)).flex_none().h(px(CELL)).flex().items_center().text_size(px(10.0)).text_color(ink.muted).child(text)
    };
    let initials = div().flex().h(px(18.0)).child(gutter("".into())).children(locale.day_initials().into_iter().map(|initial| {
        div().flex_1().flex().items_center().justify_center().text_size(px(10.0)).text_color(ink.muted).child(SharedString::from(initial))
    }));
    let rows = weeks.into_iter().map(|week| {
        let days = week.days.into_iter().map(|day| {
            let number = SharedString::from(day.number.to_string());
            if day.today {
                // Today is a filled disc, in the text's own color.
                return div().flex_1().h(px(CELL)).flex().items_center().justify_center().child(
                    div()
                        .size(px(CELL - 2.0))
                        .rounded_full()
                        .bg(ink.fg)
                        .text_color(ink.on_fg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .child(number),
                );
            }
            cell(number, !day.in_month, false)
        });
        div().flex().child(gutter(if monday_first { week.iso.to_string().into() } else { "".into() })).children(days)
    });
    div()
        .flex()
        .flex_col()
        .child(heading(locale.month_year(content.now), "", ink))
        .child(div().flex().flex_col().mt(px(4.0)).child(initials).children(rows))
}

/// The latest notifications, newest first, with their time; a button clears them.
fn feed(content: &Content) -> Div {
    let ink = content.ink;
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
            .child("Clear all")
            .on_click(move |_, _, _| center.clear())
    });
    let now = notices::now_ms();
    let rows: Vec<Div> = content
        .history
        .iter()
        .take(LISTED)
        .enumerate()
        .map(|(at, n)| {
            // The further down, the fainter: the list fades out instead of ending.
            let faded = [1.0, 1.0, 0.82, 0.55][at.min(3)];
            let text = if n.body.is_empty() { n.source.label.clone() } else { n.body.clone() };
            div()
                .flex()
                .items_start()
                .gap(px(10.0))
                .h(px(34.0))
                .opacity(faded)
                .child(
                    div()
                        .size(px(26.0))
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
                .child(div().flex_none().text_size(px(11.0)).text_color(ink.muted).child(SharedString::from(ago(now.saturating_sub(n.at)))))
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
        let weeks = month(date("2026-12-13"), true);
        assert_eq!(weeks.len(), 5);
        assert_eq!(numbers(&weeks[0]), [30, 1, 2, 3, 4, 5, 6]);
        assert_eq!(numbers(&weeks[4]), [28, 29, 30, 31, 1, 2, 3]);
        assert_eq!(weeks.iter().map(|week| week.iso).collect::<Vec<_>>(), [49, 50, 51, 52, 53]);
        assert!(!weeks[0].days[0].in_month && weeks[0].days[1].in_month && !weeks[4].days[6].in_month);
        let sunday_first = month(date("2026-12-13"), false);
        assert_eq!(numbers(&sunday_first[0]), [29, 30, 1, 2, 3, 4, 5]);
        // A week that starts on Sunday has the number of its Monday.
        assert_eq!(sunday_first[0].iso, 49);
    }

    #[test]
    fn marks_today_once_and_only_in_its_month() {
        let weeks = month(date("2026-12-13"), true);
        let today: Vec<_> = weeks.iter().flat_map(|week| week.days).filter(|day| day.today).collect();
        assert_eq!(today, [Day { number: 13, in_month: true, today: true }]);
        assert_eq!(weeks[1].days[6].number, 13);
    }

    #[test]
    fn a_month_takes_four_to_six_rows() {
        assert_eq!(month(date("2027-02-10"), true).len(), 4);
        assert_eq!(month(date("2026-08-10"), true).len(), 6);
        assert!((1..=12).all(|m| (4..=6).contains(&month(date(&format!("2026-{m:02}-15")), true).len())));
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
    fn picks_white_or_dark_text_from_the_desktop_and_a_veil_when_unsure() {
        assert!(!ink("auto", Some(0.1)).veil && ink("auto", Some(0.1)).fg.l > 0.9);
        assert!(!ink("auto", Some(0.9)).veil && ink("auto", Some(0.9)).fg.l < 0.2);
        assert!(ink("auto", Some(0.5)).veil && ink("auto", None).veil);
        // The other choices don't look at the desktop.
        assert!(ink("veil", Some(0.9)).veil && ink("veil", Some(0.9)).fg.l > 0.9);
        assert!(!ink("none", None).veil && ink("none", Some(0.9)).fg.l > 0.9);
    }
}
