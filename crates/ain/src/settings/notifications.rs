//! Settings → Notifications: how they show (in the pill, as a bubble or as a corner toast), for
//! how long and how they move, do not disturb, and who may send them.

use ain_core::{
    notifications::{Animation, Corner, MAX_RANGE, NotificationSettings, SECONDS_RANGE, Side, Speed, minutes},
    settings::test_notification,
};
use gpui_kit::{
    App, Context, FontWeight, IntoElement, ParentElement, Render, Styled, Subscription, Window,
    component::{ActiveTheme, Sizable, button::Button, h_flex, switch::Switch, v_flex},
    div,
};

use super::controls::{Choice, Edit, Number, Picker, TextBox, group, row, segmented};
use crate::{
    app::{self, Ain},
    config::Range,
    widget,
};

const LEAD: &str = "How your apps and plugins tell you things, and when they keep quiet.";

/// The built-in ways to show a notification: what is saved, and its name.
pub const FORMATS: &[(&str, &str)] = &[("pill", "In the pill"), ("bubble", "Bubble"), ("toast", "Corner toast")];
const CORNERS: &[(&str, &str)] =
    &[("top-left", "Top left"), ("top-right", "Top right"), ("bottom-left", "Bottom left"), ("bottom-right", "Bottom right")];
const SIDES: &[(&str, &str)] = &[("left", "Left"), ("center", "Center"), ("right", "Right")];
const ANIMATIONS: &[(&str, &str)] = &[("slide", "Slide"), ("fade", "Fade"), ("pop", "Pop"), ("none", "None")];
const SPEEDS: &[(&str, &str)] = &[("fast", "Fast"), ("normal", "Normal"), ("slow", "Slow")];

/// The way shown as chosen: a notifier whose plugin file is off shows as a bubble.
pub fn format_shown(stored: &str) -> &'static str {
    FORMATS.iter().find(|(id, _)| *id == stored).map_or("bubble", |(id, _)| id)
}

/// The sources as `muted` has them once `source` is turned on or off.
pub fn muted_with(muted: &[String], source: &str, on: bool) -> Vec<String> {
    let mut next: Vec<String> = muted.iter().filter(|id| *id != source).cloned().collect();
    if !on {
        next.push(source.to_string());
    }
    next
}

/// What the test button says it will do.
pub fn test_hint(quiet: bool) -> &'static str {
    if quiet { "Do not disturb is on: it goes to the history without showing." } else { "Shows one on the island, as set below." }
}

fn save(cx: &mut App, change: impl FnOnce(&mut NotificationSettings)) {
    app::save(cx, |settings| change(&mut settings.notifications));
}

fn range(range: ain_core::notifications::Range) -> Range {
    Range { min: range.min, max: range.max, step: range.step }
}

/// One end of the quiet hours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    From,
    To,
}

impl End {
    fn of(self, settings: &mut NotificationSettings) -> &mut String {
        match self {
            Self::From => &mut settings.from,
            Self::To => &mut settings.to,
        }
    }
}

/// A time's box: saves the time once it reads as one ("22:00"); left unreadable, the box shows
/// the saved time again.
fn time_box(end: End, settings: &NotificationSettings, window: &mut Window, cx: &mut Context<Notifications>) -> TextBox {
    let value = end.of(&mut settings.clone()).clone();
    TextBox::line(&value, "HH:MM", false, window, cx, move |page, edit, text, window, cx| {
        let typed = text.trim();
        if minutes(typed).is_some() {
            let typed = typed.to_string();
            return save(cx, |n| *end.of(n) = typed);
        }
        if edit == Edit::Done {
            let saved = end.of(&mut cx.global::<Ain>().settings.notifications.clone()).clone();
            let field = if end == End::From { &page.from } else { &page.to };
            field.set(&saved, window, cx);
        }
    })
}

pub struct Notifications {
    format: Picker,
    max: Number,
    seconds: Number,
    from: TextBox,
    to: TextBox,
    _settings: Subscription,
}

impl Notifications {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let now = cx.global::<Ain>().settings.notifications.clone();
        let formats = FORMATS.iter().map(|&(id, label)| Choice::new(id, label)).collect();
        let settings = cx.observe_global_in::<Ain>(window, |page, window, cx| {
            page.sync(window, cx);
            cx.notify();
        });
        Self {
            format: Picker::new(formats, format_shown(&now.format), false, window, cx, |id, cx| {
                let id = id.to_string();
                save(cx, |n| n.format = id);
            }),
            max: Number::in_range(range(MAX_RANGE), now.max, cx, |max, cx| save(cx, |n| n.max = max)),
            seconds: Number::in_range(range(SECONDS_RANGE), now.seconds, cx, |seconds, cx| save(cx, |n| n.seconds = seconds)),
            from: time_box(End::From, &now, window, cx),
            to: time_box(End::To, &now, window, cx),
            _settings: settings,
        }
    }

    fn sync(&self, window: &mut Window, cx: &mut App) {
        let now = cx.global::<Ain>().settings.notifications.clone();
        self.format.sync(format_shown(&now.format), window, cx);
        self.max.sync(now.max as f32, window, cx);
        self.seconds.sync(now.seconds as f32, window, cx);
        self.from.sync(&now.from, window, cx);
        self.to.sync(&now.to, window, cx);
    }
}

impl Render for Notifications {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let n = cx.global::<Ain>().settings.notifications.clone();
        let format = format_shown(&n.format);
        let switch = |id: &'static str, on: bool, set: fn(&mut NotificationSettings, bool), cx: &mut Context<Self>| {
            Switch::new(id).checked(on).on_click(cx.listener(move |_, on: &bool, _, cx| {
                let on = *on;
                save(cx, |n| set(n, on));
            }))
        };

        let mut show = vec![row("Show as", "Where a new notification appears.", self.format.render(180.0), cx)];
        if format == "toast" {
            let corner = segmented("corner", CORNERS, n.corner.id(), cx, |_, id, _, cx| {
                if let Some(corner) = Corner::ALL.into_iter().find(|corner| corner.id() == id) {
                    save(cx, |n| n.corner = corner);
                }
            });
            show.push(row("Corner", "Of the screen the island is on.", corner, cx));
        }
        if format == "bubble" {
            let side = segmented("side", SIDES, n.side.id(), cx, |_, id, _, cx| {
                if let Some(side) = Side::ALL.into_iter().find(|side| side.id() == id) {
                    save(cx, |n| n.side = side);
                }
            });
            show.push(row("Bubble position", "Under the pill, or beside it.", side, cx));
        }
        show.push(row("On screen at once", "Older ones leave first.", self.max.render("", cx), cx));

        let sticky = switch("sticky", n.sticky, |n, on| n.sticky = on, cx);
        let mut timing = vec![row("Keep until closed", "Notifications stay until you close them.", sticky, cx)];
        if !n.sticky {
            let bar = switch("bar", n.bar, |n, on| n.bar = on, cx);
            timing.push(row("Duration", "How long one shows.", self.seconds.render("s", cx), cx));
            timing.push(row("Time remaining bar", "A thin line along the bottom that empties until the notification leaves.", bar, cx));
        }
        let animation = segmented("animation", ANIMATIONS, n.animation.id(), cx, |_, id, _, cx| {
            if let Some(animation) = Animation::ALL.into_iter().find(|animation| animation.id() == id) {
                save(cx, |n| n.animation = animation);
            }
        });
        let speed = segmented("speed", SPEEDS, n.speed.id(), cx, |_, id, _, cx| {
            if let Some(speed) = Speed::ALL.into_iter().find(|speed| speed.id() == id) {
                save(cx, |n| n.speed = speed);
            }
        });
        timing.push(row("Animation", "How they come and go.", animation, cx));
        timing.push(row("Speed", "", speed, cx));

        let reading = vec![
            row("Larger text", "Easier to read at a glance.", switch("large-text", n.large_text, |n, on| n.large_text = on, cx), cx),
            row(
                "Action buttons",
                "Reply, Open and the like, on the notification.",
                switch("actions", n.actions, |n, on| n.actions = on, cx),
                cx,
            ),
        ];

        let mut quiet = vec![
            row(
                "Do not disturb",
                "Notifications go to the history without showing.",
                switch("quiet", n.quiet, |n, on| n.quiet = on, cx),
                cx,
            ),
            row(
                "Every day",
                "Turns do not disturb on between these times.",
                switch("schedule", n.schedule, |n, on| n.schedule = on, cx),
                cx,
            ),
        ];
        if n.schedule {
            let hours = h_flex()
                .items_center()
                .gap_2()
                .child(self.from.render(76.0))
                .child(div().text_sm().text_color(cx.theme().muted_foreground).child("to"))
                .child(self.to.render(76.0));
            quiet.push(row("From", "", hours, cx));
        }
        quiet.push(row(
            "Let urgent ones through",
            "Urgent notifications show even in do not disturb.",
            switch("urgent", n.urgent, |n, on| n.urgent = on, cx),
            cx,
        ));

        // Drawn from the list as saved, so the next change starts from it.
        let sources = widget::CATALOGUE
            .iter()
            .map(|meta| {
                let allowed = Switch::new(meta.id).checked(!n.muted.iter().any(|id| id == meta.id)).on_click(cx.listener(
                    move |_, on: &bool, _, cx| {
                        let on = *on;
                        save(cx, |n| n.muted = muted_with(&n.muted, meta.id, on));
                    },
                ));
                row(meta.label, "", allowed, cx)
            })
            .collect();

        let test = Button::new("test").label("Send a test").small().tooltip(test_hint(n.quiet)).on_click(|_, _, cx| {
            let core = cx.global::<Ain>().services.core.clone();
            test_notification(&core);
        });
        let head = h_flex().items_start().justify_between().gap_4().child(
            v_flex()
                .gap_1()
                .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child("Notifications"))
                .child(div().text_sm().text_color(cx.theme().muted_foreground).child(LEAD)),
        );
        v_flex()
            .gap_5()
            .child(head.child(div().flex_none().child(test)))
            .child(group(Some("Show"), show, cx))
            .child(group(Some("Timing and motion"), timing, cx))
            .child(group(Some("Reading"), reading, cx))
            .child(group(Some("Do not disturb"), quiet, cx))
            .child(group(Some("Allowed to notify"), sources, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_to_show_this_build_doesnt_have_shows_as_a_bubble() {
        assert_eq!(FORMATS.iter().map(|(id, _)| format_shown(id)).collect::<Vec<_>>(), ["pill", "bubble", "toast"]);
        assert_eq!(format_shown("ticker"), "bubble");
    }

    #[test]
    fn turning_a_source_off_and_on_again_leaves_the_list_as_it_was() {
        let muted = vec!["timer".to_string()];
        assert_eq!(muted_with(&muted, "media", false), ["timer", "media"]);
        assert_eq!(muted_with(&muted, "timer", false), ["timer"]);
        assert_eq!(muted_with(&muted_with(&muted, "media", false), "media", true), muted);
        assert!(muted_with(&muted, "timer", true).is_empty());
    }

    #[test]
    fn the_test_button_says_how_one_goes_while_do_not_disturb_is_on() {
        assert_eq!(test_hint(false), "Shows one on the island, as set below.");
        assert_eq!(test_hint(true), "Do not disturb is on: it goes to the history without showing.");
    }

    #[test]
    fn every_choice_the_page_offers_is_one_the_settings_read() {
        let ids = |choices: &[(&'static str, &'static str)]| choices.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        assert_eq!(ids(CORNERS), Corner::ALL.map(Corner::id));
        assert_eq!(ids(SIDES), Side::ALL.map(Side::id));
        assert_eq!(ids(ANIMATIONS), Animation::ALL.map(Animation::id));
        assert_eq!(ids(SPEEDS), Speed::ALL.map(Speed::id));
    }
}
