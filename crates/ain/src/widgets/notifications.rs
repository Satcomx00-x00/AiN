//! The Notifications tab: what the island showed, or kept while do not disturb was on, newest first.

use std::sync::Arc;

use ain_core::notifications::{BELL, HistoryChanged, Notification, Notifications};
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use super::clipboard::ago;
use crate::{
    app::Ain,
    notices::{self, now_ms},
    panel::{PanelBody, PanelCx, button, icon_button, reachable},
    surfaces::overview::model,
    ui::{self, Look},
    widget::{Meta, Tick, Widget, follow, mount},
};

pub const META: Meta = Meta {
    tab: true,
    overview: Some("notifications"),
    ..Meta::new("notifications", "Notification history", "What your apps and plugins told you, newest first.", BELL, |cx| {
        mount(cx, |cx| {
            follow(cx, |view: &mut History, HistoryChanged(history): HistoryChanged, cx| {
                view.history = history;
                cx.notify();
            });
            let center = Arc::clone(&cx.global::<Ain>().services.notifications);
            // Read at once, so the tab is not empty until the next notification.
            History { history: center.list(), center }
        })
    })
};

/// The tallest the list gets in the tab, in px: past it, it scrolls.
const LIST: f32 = 150.0;
const CLOSE: &str = r#"<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>"#;
/// The cross of the overview's rows, which is a little larger.
const CROSS: &str = r#"<path d="M4 4l8 8M12 4l-8 8"/>"#;

pub struct History {
    center: Arc<Notifications>,
    /// Newest first.
    history: Vec<Notification>,
}

/// What stands over the list: how many are new, or what the list is.
pub fn heading(history: &[Notification]) -> String {
    match history.iter().filter(|n| !n.seen).count() {
        0 => "Notifications".into(),
        unseen => format!("{unseen} new"),
    }
}

/// Who sent it, then what it says.
pub fn summary(n: &Notification) -> String {
    if n.body.is_empty() { n.source.label.clone() } else { format!("{} · {}", n.source.label, n.body) }
}

impl Widget for History {
    fn tick(&mut self, tick: Tick, cx: &mut Context<Self>) {
        if !tick.visible {
            return;
        }
        // Opening the tab is seeing them; the times move on while it is open.
        if self.history.iter().any(|n| !n.seen) {
            self.center.mark_seen();
        }
        cx.notify();
    }

    /// The notifications of each app, newest first: pressing a row does what the notification offers
    /// (or takes it away where it offers nothing), the cross takes the whole row away.
    fn panel(&mut self, panel: &mut PanelCx, cx: &mut Context<Self>) -> Option<PanelBody> {
        let look = panel.look;
        let groups = model::grouped(&self.history);
        let state = model::unread_line(&self.history);
        if groups.is_empty() {
            return Some(PanelBody::plain("Nothing new", look));
        }
        let now = now_ms();
        let rows: Vec<AnyElement> =
            groups
                .iter()
                .take(model::MOST_ROWS)
                .enumerate()
                .map(|(index, group)| {
                    let (for_row, for_cross) = (Arc::clone(&self.center), Arc::clone(&self.center));
                    let (newest, action) =
                        (group.ids.first().cloned().unwrap_or_default(), group.action.as_ref().map(|action| action.0.clone()));
                    let (ids, label) = (group.ids.clone(), group.label.clone());
                    let name = div()
                        .truncate()
                        .flex()
                        .gap(px(5.0))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(group.label.clone()))
                        .when(group.count > 1, |name| {
                            name.child(
                                div()
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(look.muted)
                                    .child(SharedString::from(format!("· {}", group.count))),
                            )
                        });
                    let text =
                        div().flex_1().min_w_0().flex().flex_col().child(name).child(
                            div().truncate().text_size(px(12.0)).text_color(look.muted).child(SharedString::from(group.latest.clone())),
                        );
                    let tile = div()
                        .size(px(28.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.0))
                        .bg(look.track)
                        .child(notices::icon(&group.icon).size(px(15.0)).text_color(look.fg));
                    let row = div()
                        .id(("note", index))
                        .h(px(model::NOTE_ROW))
                        .flex_1()
                        .min_w_0()
                        .px(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .rounded(px(9.0))
                        .border_2()
                        .border_color(gpui_kit::transparent_black())
                        .hover({
                            let hover = look.track;
                            move |row| row.bg(hover)
                        })
                        .focus_visible({
                            let ring = look.fg;
                            move |style| style.border_color(ring)
                        })
                        .cursor_pointer()
                        .role(Role::Button)
                        .aria_label(SharedString::from(format!("{label}: {}", group.latest)))
                        .child(tile)
                        .child(text)
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.0))
                                .text_color(look.muted)
                                .child(SharedString::from(ago(now.saturating_sub(group.at)))),
                        )
                        .on_click(move |_, _, _| match &action {
                            Some(action) => for_row.act(&newest, action),
                            None => for_row.remove(&newest),
                        });
                    let row = reachable(row, panel.focus(&format!("note:{index}"), cx));
                    let cross = icon_button(
                        ("note-dismiss", index),
                        CROSS,
                        "Dismiss",
                        28.0,
                        true,
                        panel.focus(&format!("note-dismiss:{index}"), cx),
                        look,
                    )
                    .on_click(move |_, _, _| {
                        for id in &ids {
                            for_cross.remove(id);
                        }
                    });
                    div().flex().items_center().gap(px(2.0)).child(row).child(cross).into_any_element()
                })
                .collect();
        let count = rows.len();
        let center = Arc::clone(&self.center);
        let clear = button("notes-clear", "Clear", false, panel.focus("notes-clear", cx), look)
            .h(px(26.0))
            .px(px(10.0))
            .my(px(-3.0))
            .on_click(move |_, _, _| center.clear());
        Some(PanelBody {
            height: model::stacked(count, model::NOTE_ROW, 0.0),
            state: (!state.is_empty()).then(|| state.into()),
            action: Some(clear.into_any_element()),
            content: div().flex().flex_col().mt(px(-4.0)).children(rows).into_any_element(),
        })
    }
}

impl Render for History {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let now = now_ms();
        let (hover, fg) = (look.hover, look.fg);
        // A quiet button: text only, until the pointer is on it.
        let ghost = move |id: gpui_kit::ElementId| {
            div()
                .id(id)
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(10.0))
                .text_size(px(11.5))
                .text_color(look.muted)
                .cursor_pointer()
                .hover(move |button| button.bg(hover).text_color(fg))
        };

        let clear = (!self.history.is_empty())
            .then(|| ghost("clear".into()).mr(px(-8.0)).on_click(cx.listener(|view, _, _, _| view.center.clear())).child("Clear all"));
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(18.0))
            .child(ui::eyebrow(heading(&self.history), &look))
            .children(clear);

        let body = if self.history.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(look.muted)
                .child("No notifications.")
                .into_any_element()
        } else {
            let rows = self.history.iter().enumerate().map(|(index, n)| {
                let actions = n.actions.iter().enumerate().map(|(at, action)| {
                    let (id, action_id) = (n.id.clone(), action.id.clone());
                    ghost(("action", at).into())
                        .bg(look.faint)
                        .on_click(cx.listener(move |view, _, _, _| view.center.act(&id, &action_id)))
                        .child(SharedString::from(action.label.clone()))
                });
                let removed = n.id.clone();
                let remove = div()
                    .id("remove")
                    .p(px(2.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .hover(move |remove| remove.bg(hover))
                    .on_click(cx.listener(move |view, _, _, _| view.center.remove(&removed)))
                    .child(ui::icon(CLOSE).size(px(12.0)).text_color(look.muted));
                let title = div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(n.title.clone())))
                    .when(!n.seen, |title| title.child(div().size(px(6.0)).flex_none().rounded_full().bg(look.fg)));
                div()
                    .id(("notice", index))
                    .flex()
                    .flex_none()
                    .items_start()
                    .gap(px(9.0))
                    .p(px(6.0))
                    .rounded(px(9.0))
                    .hover(move |row| row.bg(hover))
                    .child(
                        div()
                            .size(px(20.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .bg(look.track)
                            .child(notices::icon(&n.icon).size(px(12.0)).text_color(look.muted)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .text_size(px(12.5))
                            .child(title)
                            .child(div().truncate().text_color(look.muted).child(SharedString::from(summary(n))))
                            .when(!n.actions.is_empty(), |text| text.child(div().flex().gap(px(4.0)).mt(px(4.0)).children(actions))),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap(px(2.0))
                            .text_size(px(11.0))
                            .text_color(look.muted)
                            .child(SharedString::from(ago(now.saturating_sub(n.at))))
                            .child(remove),
                    )
            });
            // Rows reach a little past the heading on both sides, so their text lines up with it.
            div()
                .id("notices")
                .max_h(px(LIST))
                .mx(px(-6.0))
                .pb(px(8.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .overflow_y_scroll()
                .children(rows)
                .into_any_element()
        };

        // With something to list, the tab is as tall as its rows, so the panel holds a whole one, buttons included.
        let tab = div().flex().flex_col().gap(px(4.0)).child(head).child(body);
        if self.history.is_empty() { tab.flex_1().min_h_0() } else { tab }
    }
}

#[cfg(test)]
mod tests {
    use ain_core::notifications::{Center, Moment, Notice, Source};

    use super::*;

    fn history(posts: &[Notice]) -> Center {
        let mut center = Center::new(|| Moment { at: 1_000_000, minute: 720 });
        for notice in posts {
            center.post(&Source::new("mail", "Mail", "<path/>"), notice.clone());
        }
        center
    }

    #[test]
    fn lists_the_history_newest_first_and_says_how_many_are_new() {
        assert_eq!(heading(&[]), "Notifications");
        let mut center = history(&[Notice::new("One"), Notice::new("Two").body("body")]);
        assert_eq!(center.list().iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["Two", "One"]);
        assert_eq!(center.list().iter().map(summary).collect::<Vec<_>>(), ["Mail · body", "Mail"]);
        assert_eq!(heading(center.list()), "2 new");
        center.mark_seen();
        assert_eq!(heading(center.list()), "Notifications");
    }

    #[test]
    fn keeps_their_times_current() {
        let center = history(&[Notice::new("One")]);
        let at = center.list()[0].at;
        assert_eq!(ago(at.saturating_sub(at)), "now");
        assert_eq!(ago((at + 5 * 60_000).saturating_sub(at)), "5m");
    }
}
