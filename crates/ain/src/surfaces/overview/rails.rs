//! The two rails beside the chat, where the screen has the room for them: the conversations on the
//! left, to move between with a click or with Alt and the up and down arrows, and the agent on the
//! right, which one is in use and what it has (its commands, its skills, its MCP servers).

use ain_core::features::cockpit::SlashKind;
use gpui_kit::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use super::{
    Host, model,
    panels::{icon_button, reachable},
};
use crate::{
    ui::{self, Look, color, faded},
    widgets::clipboard::ago,
};

const ROW: f32 = 52.0;
const NEW: &str = r#"<path d="M8 3.25v9.5M3.25 8h9.5"/>"#;
const CHECK: &str = r#"<path d="M3.5 8.5l3 3 6-7"/>"#;

/// A rail's frame: what it is about, and its body.
fn frame(
    id: &'static str,
    title: &'static str,
    note: Option<String>,
    tool: Option<AnyElement>,
    body: impl IntoElement,
    look: &Look,
) -> Stateful<Div> {
    div()
        .id(id)
        .occlude()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(14.0))
        .border_1()
        .border_color(faded(look.palette.fg, 0.10))
        .bg(color(look.palette.bg))
        .role(Role::Group)
        .aria_label(title)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.0))
                .h(px(48.0))
                .pl(px(16.0))
                .pr(px(8.0))
                .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(look.muted)
                        .child(SharedString::from(note.unwrap_or_default())),
                )
                .children(tool),
        )
        .child(body)
}

impl Host {
    /// The conversations, the latest first: the one open is marked, a click takes another up again.
    pub(super) fn rail_conversations(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = model::busy(&self.data.agent);
        let held = (self.data.agent.held.clone(), self.data.agent.held_id.clone());
        let list = self.chat.sessions.list().to_vec();
        let now = super::now_ms();
        let started = !self.data.agent.entries.is_empty() || self.data.agent.harness.is_some() || self.data.agent.held.is_some();
        let new = icon_button("rail-new", NEW, "New chat", 32.0, true, self.handles.get("rail-new", live && !busy, cx), look)
            .when(busy || !started, |button| button.opacity(0.4))
            .on_click(cx.listener(move |host, _, window, cx| {
                if started && !model::busy(&host.data.agent) {
                    host.new_chat(window, cx);
                }
            }))
            .into_any_element();
        let rows: Vec<AnyElement> = list
            .iter()
            .enumerate()
            .map(|(at, summary)| {
                let shown = held.0.as_deref() == Some(summary.harness.as_str()) && held.1.as_deref() == Some(summary.id.as_str());
                let opened = summary.clone();
                let since = ago(now.saturating_sub(summary.updated));
                let when = if since == "now" { "now".to_string() } else { format!("{since} ago") };
                let row = div()
                    .id(("rail-conversation", at))
                    .flex()
                    .flex_none()
                    .flex_col()
                    .justify_center()
                    .gap(px(2.0))
                    .h(px(ROW))
                    .mx(px(6.0))
                    .px(px(10.0))
                    .rounded(px(10.0))
                    .border_2()
                    .border_color(gpui_kit::transparent_black())
                    .when(shown, |row| row.bg(look.accent_soft))
                    .when(busy, |row| row.opacity(0.55))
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
                    .aria_label(SharedString::from(format!("{}, {} , {when}", summary.title, model::harness_name(&summary.harness))))
                    .aria_toggled(if shown { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
                    .when(!busy && !shown, |row| {
                        row.on_click(cx.listener(move |host, _, window, cx| host.open_conversation(&opened, window, cx)))
                    })
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child(SharedString::from(summary.title.clone())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(look.muted)
                            .child(SharedString::from(format!("{} · {when}", model::harness_name(&summary.harness)))),
                    );
                reachable(row, self.handles.get(&format!("rail-conversation:{at}"), live && !busy, cx)).into_any_element()
            })
            .collect();
        let body = div()
            .id("rail-conversations-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pb(px(8.0))
            .overflow_y_scroll()
            .children(if rows.is_empty() {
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
            })
            .child(
                div()
                    .flex_none()
                    .px(px(16.0))
                    .pt(px(8.0))
                    .text_size(px(11.0))
                    .text_color(look.muted)
                    .child("Alt+↑ and Alt+↓ move between them."),
            );
        frame("rail-conversations", "Conversations", (!list.is_empty()).then(|| format!("{}", list.len())), Some(new), body, look)
    }

    /// The agent in use, the others to choose between, and what the one in use has.
    pub(super) fn rail_agent(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = model::busy(&self.data.agent);
        let current = self.current_harness(cx);
        let harnesses = self.chat.sessions.harnesses().to_vec();
        let commands = self.slash_commands();
        let skills = commands.iter().filter(|command| command.kind == SlashKind::Skill).count();
        let plain = commands.len() - skills;
        let servers = self.chat.slash.servers();
        let (line, mood) = {
            let (_, line, mood) = model::agent_line(&self.data.agent);
            (line, mood)
        };
        let tint = match mood {
            model::Mood::Quiet => look.muted,
            model::Mood::Working => look.accent,
            model::Mood::Asking => look.warn,
            model::Mood::Wrong => look.hot,
        };
        let agents: Vec<AnyElement> = harnesses
            .iter()
            .enumerate()
            .map(|(at, harness)| {
                let chosen = harness.id == current;
                let picked = harness.clone();
                let row = div()
                    .id(("rail-agent", at))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(36.0))
                    .mx(px(6.0))
                    .px(px(10.0))
                    .rounded(px(10.0))
                    .border_2()
                    .border_color(gpui_kit::transparent_black())
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .when(chosen, |row| row.bg(look.accent_soft))
                    .when(!harness.installed, |row| row.text_color(look.muted))
                    .when(busy && !chosen, |row| row.opacity(0.55))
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
                    .aria_label(SharedString::from(format!(
                        "{}{}",
                        harness.label,
                        if chosen {
                            ", in use"
                        } else if harness.installed {
                            ""
                        } else {
                            ", not installed"
                        }
                    )))
                    .aria_toggled(if chosen { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
                    .when(!busy && !chosen, |row| {
                        row.on_click(cx.listener(move |host, _, window, cx| host.switch_harness(&picked, window, cx)))
                    })
                    .child(div().size(px(7.0)).flex_none().rounded_full().bg(if harness.installed {
                        look.ok
                    } else {
                        look.muted.opacity(0.5)
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(SharedString::from(harness.label.clone())))
                    .children(chosen.then(|| ui::icon(CHECK).size(px(13.0)).text_color(look.accent)))
                    .children(
                        (!harness.installed).then(|| div().flex_none().text_size(px(11.0)).text_color(look.muted).child("not installed")),
                    );
                reachable(row, self.handles.get(&format!("rail-agent:{}", harness.id), live && !busy && !chosen, cx)).into_any_element()
            })
            .collect();
        let mut count = |id: &'static str, label: &'static str, number: usize, look: &Look, cx: &mut Context<Self>| {
            let row = div()
                .id(id)
                .flex()
                .items_center()
                .justify_between()
                .h(px(34.0))
                .mx(px(6.0))
                .px(px(10.0))
                .rounded(px(10.0))
                .border_2()
                .border_color(gpui_kit::transparent_black())
                .text_size(px(13.0))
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
                .aria_label(SharedString::from(format!("{number} {label}: list them")))
                .on_click(cx.listener(|host, _, _, cx| host.toggle_extensions(cx)))
                .child(label)
                .child(div().text_color(look.muted).child(SharedString::from(number.to_string())));
            reachable(row, self.handles.get(&format!("rail-{id}"), live, cx)).into_any_element()
        };
        let section = |title: &'static str| {
            div()
                .px(px(16.0))
                .pt(px(12.0))
                .pb(px(4.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(look.muted)
                .child(title)
        };
        let body = div()
            .id("rail-agent-body")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pb(px(8.0))
            .overflow_y_scroll()
            .child(
                div()
                    .px(px(16.0))
                    .pb(px(6.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(12.0))
                    .text_color(look.muted)
                    .child(div().size(px(7.0)).flex_none().rounded_full().bg(tint))
                    .child(div().truncate().child(SharedString::from(line))),
            )
            .children(agents)
            .child(section("WHAT IT HAS"))
            .child(count("commands", "Commands", plain, look, cx))
            .child(count("skills", "Skills", skills, look, cx))
            .child(count("servers", "MCP servers", servers, look, cx));
        frame("rail-agent", "Agent", None, None, body, look)
    }

    /// Alt and the arrows: the conversation before or after the one open, in the list.
    pub(super) fn step_conversation(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        if model::busy(&self.data.agent) {
            return;
        }
        let list = self.chat.sessions.list().to_vec();
        let held = (self.data.agent.held.clone(), self.data.agent.held_id.clone());
        let at = list
            .iter()
            .position(|summary| held.0.as_deref() == Some(summary.harness.as_str()) && held.1.as_deref() == Some(summary.id.as_str()));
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
