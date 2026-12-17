//! Time, date and week.

use gpui_kit::{Context, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, px};
use jiff::Zoned;

use crate::{
    app::Ain,
    locale::{Locale, local},
    options::{Field, Kind},
    ui::Look,
    widget::{Glance, Meta, Tick, Widget, mount},
};

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    overview: Some("today"),
    options: &[
        Field::new(
            "format",
            "Time format",
            Kind::Choice { default: "auto", choices: &[("auto", "System"), ("24", "24-hour"), ("12", "12-hour")] },
        ),
        Field::new("seconds", "Seconds in the tab", Kind::Toggle(true)),
        Field::new(
            "show",
            "On the pill",
            Kind::Choice { default: "time", choices: &[("time", "Time"), ("date", "Date"), ("both", "Both")] },
        )
        .pill(),
    ],
    ..Meta::new("clock", "Clock", "Time, date and week.", r#"<circle cx="8" cy="8" r="6.25"/><path d="M8 4.75V8l2.25 1.5"/>"#, |cx| {
        mount(cx, |_| Clock { now: 0 })
    })
};

pub struct Clock {
    /// Unix time in milliseconds, as of the last beat.
    now: u64,
}

/// What the clock says on the pill: the time, the date, or both. `format` is "auto" to follow
/// the system's clock, "12" or "24" to force one.
pub fn glance_text(time: &Zoned, locale: Locale, format: &str, show: &str) -> String {
    let (hours, date) = (locale.time(time, format), locale.short_date(time));
    match show {
        "date" => date,
        "both" => format!("{date} {hours}"),
        _ => hours,
    }
}

/// What the clock says on the pill at `now`, as the settings have it.
pub fn glance_at(now: u64, settings: &crate::config::Settings) -> Glance {
    let (format, show) = (settings.text(META.id, "format").unwrap_or("auto"), settings.text(META.id, "show").unwrap_or("time"));
    Glance::text(glance_text(&local(now), Locale::system(), format, show))
}

impl Widget for Clock {
    fn glance(&self, now: u64, cx: &gpui_kit::App) -> Option<Glance> {
        Some(glance_at(now, &cx.global::<Ain>().settings))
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
        let (time, locale) = (local(self.now), Locale::system());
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
                    .child(line(locale.time(&time, format)))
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
                    .child(div().text_size(px(13.0)).child(line(locale.long_date(&time))))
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
    fn says_the_time_the_date_or_both_on_the_pill() {
        let afternoon = at("2026-12-09T15:04:05[UTC]");
        let french = Locale::of("fr-FR");
        assert_eq!(glance_text(&afternoon, french, "auto", "time"), "15:04");
        assert_eq!(glance_text(&afternoon, french, "auto", "date"), "mer. 9");
        assert_eq!(glance_text(&afternoon, french, "12", "both"), "mer. 9 03:04 PM");
        assert_eq!(glance_text(&afternoon, Locale::of("en-US"), "auto", "both"), "Wed 9 03:04 PM");
        assert_eq!(glance_text(&afternoon, Locale::of("en-US"), "24", "nonsense"), "15:04");
    }

    #[test]
    fn the_pill_option_is_offered_with_the_pill() {
        let on_pill: Vec<&str> = META.options.iter().filter(|field| field.pill).map(|field| field.key).collect();
        assert_eq!(on_pill, ["show"]);
    }

    #[test]
    fn weeks_follow_iso_8601() {
        assert_eq!(at("2026-12-09T12:00:00[UTC]").date().iso_week_date().week(), 50);
        // The first days of January may still belong to the last week of the year before.
        assert_eq!(at("2027-01-01T12:00:00[UTC]").date().iso_week_date().week(), 53);
    }
}
