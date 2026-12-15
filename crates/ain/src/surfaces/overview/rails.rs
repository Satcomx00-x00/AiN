//! The rail of conversations on the chat's left, where the screen has the room for it: every
//! conversation kept, the latest first and the one open marked, to move between with a click or with
//! Alt and the up and down arrows, and to forget. Where there is no room, the same rows are in a
//! dropdown under the conversation's title (`sessions.rs`).

use ain_core::features::cockpit::conversations::Summary;
use gpui_kit::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use super::{
    Host, model,
    panels::{button, icon_button, reachable},
    sessions::Sessions,
};
use crate::{
    ui::{Look, color, faded},
    widgets::clipboard::ago,
};

const ROW: f32 = 56.0;
const TRASH: &str = r#"<path d="M3.5 4.5h9M6.5 4.5V3h3v1.5M5 4.5l.5 8.5h5l.5-8.5"/>"#;

/// How long ago, in words.
fn when(now: u64, then: u64) -> String {
    let since = ago(now.saturating_sub(then));
    if since == "now" { "just now".into() } else { format!("{since} ago") }
}

impl Host {
    /// One conversation of a list: its title and which agent it is with and when, a click to take it
    /// up again, and a button to forget it (the second click does).
    #[allow(clippy::too_many_arguments, reason = "everything a row draws with comes from the one render")]
    pub(super) fn conversation_row(
        &mut self,
        at: usize,
        summary: &Summary,
        held: &(Option<String>, Option<String>),
        now: u64,
        live: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = model::busy(&self.data.agent);
        let shown = Sessions::is_open(summary, held);
        let confirming = self.chat.sessions.forgetting(summary);
        let (opened, forgotten) = (summary.clone(), summary.clone());
        let meta = format!("{} · {}", model::harness_name(&summary.harness), when(now, summary.updated));
        let open = div()
            .id(("conversation", at))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(2.0))
            .pl(px(12.0))
            .rounded(px(10.0))
            .border_2()
            .border_color(gpui_kit::transparent_black())
            .cursor_pointer()
            .focus_visible({
                let ring = look.fg;
                move |style| style.border_color(ring)
            })
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{}, {meta}", summary.title)))
            .aria_toggled(if shown { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
            .when(!busy && !shown, |row| row.on_click(cx.listener(move |host, _, window, cx| host.open_conversation(&opened, window, cx))))
            .child(div().truncate().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).child(SharedString::from(summary.title.clone())))
            .child(div().truncate().text_size(px(11.5)).text_color(look.muted).child(SharedString::from(meta)));
        let open = reachable(open, self.handles.get(&format!("conversation:{at}"), live && !busy && !shown, cx));
        let forget = if confirming {
            button(("forget", at), "Forget it?", false, self.handles.get(&format!("forget:{at}"), live, cx), look)
                .on_click(cx.listener(move |host, _, _, cx| host.forget_conversation(&forgotten, cx)))
                .into_any_element()
        } else {
            icon_button(
                ("forget", at),
                TRASH,
                "Forget this conversation",
                30.0,
                true,
                self.handles.get(&format!("forget:{at}"), live, cx),
                look,
            )
            .on_click(cx.listener(move |host, _, _, cx| host.forget_conversation(&forgotten, cx)))
            .into_any_element()
        };
        div()
            .id(("conversation-row", at))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .h(px(ROW))
            .mx(px(6.0))
            .pr(px(4.0))
            .rounded(px(12.0))
            .when(shown, |row| row.bg(look.accent_soft))
            .when(busy && !shown, |row| row.opacity(0.55))
            .hover({
                let hover = look.track;
                move |row| row.bg(hover)
            })
            .child(open)
            .child(forget)
            .into_any_element()
    }

    /// The rail: the conversations, with how many there are and the keys that move between them.
    pub(super) fn rail_conversations(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let list = self.chat.sessions.list().to_vec();
        let held = (self.data.agent.held.clone(), self.data.agent.held_id.clone());
        let now = super::now_ms();
        let rows: Vec<AnyElement> =
            list.iter().enumerate().map(|(at, summary)| self.conversation_row(at, summary, &held, now, live, look, cx)).collect();
        let body = div().id("rail-conversations-list").flex_1().min_h_0().flex().flex_col().pb(px(8.0)).overflow_y_scroll().children(
            if rows.is_empty() {
                vec![
                    div()
                        .px(px(16.0))
                        .text_size(px(12.5))
                        .text_color(look.muted)
                        .child("None yet: what you ask is kept here.")
                        .into_any_element(),
                ]
            } else {
                rows
            },
        );
        div()
            .id("rail-conversations")
            .occlude()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(16.0))
            .border_1()
            .border_color(faded(look.palette.fg, 0.12))
            .bg(color(look.palette.bg))
            .shadow_lg()
            .role(Role::Group)
            .aria_label("Conversations")
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(64.0))
                    .px(px(18.0))
                    .border_b_1()
                    .border_color(faded(look.palette.fg, 0.08))
                    .child(div().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).child("Conversations"))
                    .child(div().flex_1().text_size(px(12.0)).text_color(look.muted).child(SharedString::from(if list.is_empty() {
                        String::new()
                    } else {
                        list.len().to_string()
                    }))),
            )
            .child(body)
            .child(
                div()
                    .flex_none()
                    .px(px(18.0))
                    .py(px(12.0))
                    .border_t_1()
                    .border_color(faded(look.palette.fg, 0.08))
                    .text_size(px(11.5))
                    .text_color(look.muted)
                    .child("Alt+↑ and Alt+↓ move between them."),
            )
    }

    /// Alt and the arrows: the conversation before or after the one open, in the list.
    pub(super) fn step_conversation(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        if model::busy(&self.data.agent) {
            return;
        }
        let list = self.chat.sessions.list().to_vec();
        let held = (self.data.agent.held.clone(), self.data.agent.held_id.clone());
        let at = list.iter().position(|summary| Sessions::is_open(summary, &held));
        // Up is toward the latest; with none open, either goes to the first.
        let next = match (at, up) {
            (Some(at), true) => at.checked_sub(1),
            (Some(at), false) => Some(at + 1),
            (None, _) => Some(0),
        };
        if let Some(summary) = next.and_then(|at| list.get(at)) {
            self.open_conversation(summary, window, cx);
        }
    }
}
