//! Time, date and week.

use gpui_kit::{Context, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, px};
use jiff::{Timestamp, Zoned, tz::TimeZone};

use crate::{
    app::Ain,
    options::{Field, Kind},
    ui::Look,
    widget::{Glance, Meta, Tick, Widget, mount},
};

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    options: &[
        Field::new(
            "format",
            "Time format",
            Kind::Choice { default: "auto", choices: &[("auto", "System"), ("24", "24-hour"), ("12", "12-hour")] },
        ),
        Field::new("seconds", "Seconds in the tab", Kind::Toggle(true)),
    ],
    ..Meta::new("clock", "Clock", "Time, date and week.", r#"<circle cx="8" cy="8" r="6.25"/><path d="M8 4.75V8l2.25 1.5"/>"#, |cx| {
        mount(cx, |_| Clock { now: 0 })
    })
};

pub struct Clock {
    /// Unix time in milliseconds, as of the last beat.
    now: u64,
}

fn local(now: u64) -> Zoned {
    Timestamp::from_millisecond(now as i64).unwrap_or(Timestamp::UNIX_EPOCH).to_zoned(TimeZone::system())
}

/// Hours and minutes in the chosen format: "12" for a 12-hour clock, anything else for 24 hours.
pub fn hours_minutes(time: &Zoned, format: &str) -> String {
    if format == "12" { time.strftime("%-I:%M %p").to_string() } else { time.strftime("%H:%M").to_string() }
}

impl Widget for Clock {
    fn glance(&self, now: u64, cx: &gpui_kit::App) -> Option<Glance> {
        let format = cx.global::<Ain>().settings.text(META.id, "format").unwrap_or("auto");
        Some(Glance::text(hours_minutes(&local(now), format)))
    }

    fn tick(&mut self, tick: Tick, cx: &mut Context<Self>) {
        self.now = tick.now;
        if tick.visible {
            cx.notify();
        }
    }
}

impl Render for Clock {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ain = cx.global::<Ain>();
        let (format, seconds) = (ain.settings.text(META.id, "format").unwrap_or("auto"), ain.settings.flag(META.id, "seconds", true));
        let look = Look::new(ain.palette);
        let muted = look.muted;
        let time = local(self.now);
        let line = |text: String| -> SharedString { text.into() };
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .text_size(px(40.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(40.0))
                    .text_color(look.fg)
                    .child(line(hours_minutes(&time, format)))
                    .children(seconds.then(|| {
                        div()
                            .ml(px(6.0))
                            .text_size(px(18.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(muted)
                            .child(line(time.strftime("%S").to_string()))
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(13.0)).child(line(time.strftime("%A %-d %B").to_string())))
                    .child(div().text_size(px(12.0)).text_color(muted).child(line(format!("Week {}", time.date().iso_week_date().week())))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Zoned {
        text.parse().unwrap()
    }

    #[test]
    fn shows_the_time_in_the_chosen_format() {
        let afternoon = at("2026-12-09T15:04:05[UTC]");
        assert_eq!(hours_minutes(&afternoon, "24"), "15:04");
        assert_eq!(hours_minutes(&afternoon, "auto"), "15:04");
        assert_eq!(hours_minutes(&afternoon, "12"), "3:04 PM");
        assert_eq!(hours_minutes(&at("2026-12-09T00:30:00[UTC]"), "12"), "12:30 AM");
    }

    #[test]
    fn weeks_follow_iso_8601() {
        assert_eq!(at("2026-12-09T12:00:00[UTC]").date().iso_week_date().week(), 50);
        // The first days of January may still belong to the last week of the year before.
        assert_eq!(at("2027-01-01T12:00:00[UTC]").date().iso_week_date().week(), 53);
    }
}
