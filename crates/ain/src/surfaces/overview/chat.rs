//! The agent's chat, in the middle of the overview: the conversation with the harness the cockpit
//! drives, whole. What the user asked sits on the right, what the agent answers on the left (as
//! Markdown, which can be selected), each tool call and the plan on a line of its own, and a
//! request for a yes as a card in the conversation, answered with the keyboard or the pointer.
//! The field under it grows with what is typed; Enter sends and Shift+Enter starts a line. The
//! conversation follows what is new while it is read from its end, and stays where it is read
//! when it is not. It is the cockpit's own: the popup and the pill show the same one.

use std::time::Duration;

use ain_core::features::cockpit::{Ask, Command, Confirm, Entry, Phase, Step, ToolStatus, Voice};
use gpui_kit::{
    AnyElement, AppContext, ClipboardItem, Context, Div, Entity, Focusable, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Role, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, Window,
    component::{
        input::{InputEvent, Textarea, TextareaState},
        shimmer::ShimmerText,
        text::TextView,
    },
    div,
    prelude::FluentBuilder,
    px, relative,
};

use super::{
    Host, Then,
    model::{self, Mood},
    motion::{self, Arrival},
    panels::{button, icon_button, reachable},
};
use crate::{
    app::Ain,
    ui::{self, Look, color, faded},
    widgets::cockpit::{self, KEYS, kind_line, status_text},
};

const SEND: &str = r#"<path d="M8 13V3M3.75 7.25 8 3l4.25 4.25"/>"#;
const STOP: &str = r#"<rect x="4.5" y="4.5" width="7" height="7" rx="1.5"/>"#;
const MIC: &str = r#"<rect x="6" y="2" width="4" height="7.5" rx="2"/><path d="M3.75 7.75a4.25 4.25 0 0 0 8.5 0M8 12v2.25"/>"#;
const SLASH: &str = r#"<path d="M10.25 2.5 5.75 13.5"/>"#;
const EXTENSIONS: &str = r#"<path d="M6 3.75a1.5 1.5 0 0 1 3 0V5h2.5v2.5h1.25a1.5 1.5 0 0 1 0 3H11.5V13H9v-1.25a1.5 1.5 0 0 0-3 0V13H3.5v-2.5h1.25a1.5 1.5 0 0 0 0-3H3.5V5H6z"/>"#;
const CHEVRON: &str = r#"<path d="M4 6.25l4 4 4-4"/>"#;
const NEW: &str = r#"<path d="M8 3.25v9.5M3.25 8h9.5"/>"#;
const COPY: &str = r#"<rect x="5.5" y="5.5" width="7.5" height="7.5" rx="1.5"/><path d="M10.5 3.5A1.25 1.25 0 0 0 9.25 2h-5A1.25 1.25 0 0 0 3 3.25v5A1.25 1.25 0 0 0 4.25 9.5"/>"#;
const CHECK: &str = r#"<path d="M3.5 8.5l3 3 6-7"/>"#;
const CROSS: &str = r#"<path d="M4.25 4.25l7.5 7.5M11.75 4.25l-7.5 7.5"/>"#;
const RING: &str = r#"<circle cx="8" cy="8" r="4.5"/>"#;
const ARC: &str = r#"<path d="M13.5 8A5.5 5.5 0 1 1 8 2.5"/>"#;
const WARNING: &str = r#"<path d="M8 2.25 14.25 13H1.75z"/><path d="M8 6.5v3M8 11.25v.01"/>"#;

/// How long "Copied" stays on a button that copied.
const COPIED_FOR: u64 = 1_500;
/// The space under the chat for the hint bar, and the tallest it gets.
const FOOT: f32 = 72.0;
/// The room between a rail and the chat.
const RAIL_GAP: f32 = 16.0;
const TALLEST: f32 = 840.0;

/// What a button copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Copied {
    Reply(usize),
    Command,
}

/// The chat's own state: the field, where the conversation is read, and what was just copied. The
/// conversation itself is the cockpit's, kept with the overview's data.
pub struct Chat {
    pub(super) input: Entity<TextareaState>,
    /// The commands the field offers after a slash, and the sheet of extensions.
    pub(super) slash: super::slash::Slashes,
    /// The agents and conversations sheet.
    pub(super) sessions: super::sessions::Sessions,
    pub(super) list: ScrollHandle,
    /// How much the conversation held when it was last followed.
    followed: (usize, usize),
    /// What was copied and when, in Unix milliseconds.
    copied: Option<(Copied, u64)>,
    /// In the tree: hidden, it stays while it folds away, then goes, so the keyboard doesn't reach it.
    mounted: bool,
    /// Which showing or hiding was last, so a timer of an earlier one does nothing.
    turn: u64,
    _listening: Subscription,
}

impl Chat {
    pub fn new(window: &mut Window, cx: &mut Context<Host>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 6).submit_on_enter(true).placeholder("Message your agent…"));
        // Enter sends, Shift+Enter starts a line: the field says which it was.
        let listening = cx.subscribe_in(&input, window, |host, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { shift: false, .. } => host.send_typed(window, cx),
            InputEvent::Change => host.typed_changed(cx),
            _ => {}
        });
        let list = ScrollHandle::new();
        // It opens on the end of what was said.
        list.scroll_to_bottom();
        let mounted = model::is_shown(&super::hidden_panels(cx), model::CHAT_ID);
        Self {
            input,
            slash: Default::default(),
            sessions: Default::default(),
            list,
            followed: (0, 0),
            copied: None,
            mounted,
            turn: 0,
            _listening: listening,
        }
    }

    /// Lets "Copied" go once it has been said for a while.
    pub fn tick(&mut self, now: u64) {
        if self.copied.is_some_and(|(_, at)| now.saturating_sub(at) > COPIED_FOR) {
            self.copied = None;
        }
    }
}

/// Where the text goes, as the chat's own writing: one size, one rhythm.
fn prose() -> Div {
    div().text_size(px(14.0)).line_height(px(21.0))
}

impl Host {
    /// Whether the window has room for the chat beside the columns.
    pub(super) fn chat_fits(&self, window: &Window) -> bool {
        model::chat_width(f32::from(window.viewport_size().width), super::COLUMN, super::MARGIN).is_some()
    }

    /// Takes what the cockpit says now. A conversation read from its end follows what is new; one
    /// read higher up stays where it is.
    pub(super) fn chat_follow(&mut self, next: &ain_core::features::cockpit::View) {
        let size = model::transcript_size(next);
        if std::mem::replace(&mut self.chat.followed, size) == size {
            return;
        }
        let (scrolled, most) = (-f32::from(self.chat.list.offset().y), f32::from(self.chat.list.max_offset().y));
        if model::at_end(scrolled, most) {
            self.chat.list.scroll_to_bottom();
        }
    }

    /// Whether the chat is on show, as the settings say.
    pub(super) fn chat_shown(&self, cx: &gpui_kit::App) -> bool {
        model::is_shown(&super::hidden_panels(cx), model::CHAT_ID)
    }

    /// The bar's button: shows the chat and puts the keyboard in it, or hides it. Where the columns
    /// leave no room for it, the agent's own window is what it opens.
    pub(super) fn toggle_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.chat_fits(window) {
            return self.leave(Then::Ask, window, cx);
        }
        if self.chat_shown(cx) { self.set_chat_shown(false, window, cx) } else { self.open_chat(window, cx) }
    }

    /// Shows the chat if it was hidden, and puts the keyboard in its field.
    pub(super) fn open_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.chat_shown(cx) {
            self.set_chat_shown(true, window, cx);
        }
        // A chat that was not in the tree yet gets its field a moment later, once it is.
        cx.spawn_in(window, async move |host, cx| {
            cx.background_executor().timer(Duration::from_millis(60)).await;
            let _ = host.update_in(cx, |host, window, cx| host.focus_chat(window, cx));
        })
        .detach();
    }

    /// Shows or hides the chat, and keeps the choice: it glides in, or folds away and leaves the tree.
    fn set_chat_shown(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.chat.turn += 1;
        if shown {
            self.chat.mounted = true;
        } else {
            let turn = self.chat.turn;
            // The keyboard leaves the field with it.
            window.focus(&self.focus, cx);
            cx.spawn(async move |host, cx| {
                cx.background_executor().timer(Duration::from_millis(600)).await;
                let _ = host.update(cx, |host, cx| {
                    if host.chat.turn == turn {
                        host.chat.mounted = false;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        // Said outright rather than toggled: asking for what already is changes nothing.
        let mut hidden = super::hidden_panels(cx);
        hidden.retain(|id| id != model::CHAT_ID);
        if !shown {
            hidden.push(model::CHAT_ID.to_string());
        }
        crate::app::save(cx, |settings| settings.set_option(super::META.id, "hidden", serde_json::json!(hidden)));
        cx.notify();
    }

    /// Puts the keyboard in the field.
    pub(super) fn focus_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat.input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Whether the field has the keyboard: the keys that mean something to the overview are text then.
    pub(super) fn chat_focused(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.chat.input.read(cx).focus_handle(cx).is_focused(window)
    }

    /// Sends what is typed and empties the field.
    fn send_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.chat.input.read(cx).value();
        let Some(text) = model::to_send(&typed, &self.data.agent) else { return };
        self.chat.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.ask(&text, cx);
    }

    /// Asks the agent something: what was asked is the first thing to see of it.
    fn ask(&mut self, text: &str, cx: &mut Context<Self>) {
        self.chat.list.scroll_to_bottom();
        if let Err(e) = cx.global::<Ain>().services.cockpit.ask(text) {
            eprintln!("ain: overview: couldn't ask the agent: {e}");
        }
    }

    /// Copies `text` for the clipboard, and says so on the button that did it.
    fn copy(&mut self, text: String, what: Copied, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.chat.copied = Some((what, self.data.now));
        cx.notify();
    }

    /// The chat, in the middle: its header, the conversation, and the field to write in. `None`
    /// where the columns leave no room for it.
    pub(super) fn chat(
        &mut self,
        look: &Look,
        live: bool,
        arrival: Arrival,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.chat.mounted {
            return None;
        }
        // Folding away, it can't be tabbed to.
        let live = live && self.chat_shown(cx);
        let viewport = window.viewport_size();
        let width = model::chat_width(f32::from(viewport.width), super::COLUMN, super::MARGIN)?;
        let height = (f32::from(viewport.height) - super::COLUMNS_TOP - FOOT).clamp(320.0, TALLEST);
        let card = div()
            .id("chat")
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
            .aria_label("Agent chat")
            .child(self.chat_header(look, live, cx))
            .child(self.chat_conversation(look, live, cx))
            .child(self.chat_composer(look, live, cx))
            // The field and its list of commands have their own use for these keys: the card takes
            // them on their way down to the field, while the list is up.
            .capture_action(cx.listener(|host, _: &gpui_kit::component::input::MoveDown, _, cx| {
                if host.palette_step(true, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|host, _: &gpui_kit::component::input::MoveUp, _, cx| {
                if host.palette_step(false, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|host, _: &gpui_kit::component::input::Enter, window, cx| {
                if host.palette_accept(window, cx) {
                    cx.stop_propagation();
                }
            }))
            // Escape puts the list away first, then gives the keyboard back to the overview.
            .capture_action(cx.listener(|host, _: &gpui_kit::component::input::Escape, window, cx| {
                if host.chat_focused(window, cx) {
                    cx.stop_propagation();
                    if !host.palette_dismiss(cx) {
                        window.focus(&host.focus, cx);
                    }
                }
            }));
        let target = if self.chat_shown(cx) { arrival.target } else { 0.0 };
        let card = motion::present(card, "chat", target, arrival.config, (0.0, 14.0));
        let left = ((f32::from(viewport.width) - width) / 2.0).max(0.0);
        // Beside it, where there is room: the conversations to move between, and the agent. In this
        // order Tab goes through the first, then the chat, then the second.
        let rails = model::rail_width(f32::from(viewport.width), super::COLUMN, super::MARGIN, width).map(|rail| {
            let (one, two) = (self.rail_conversations(look, live, cx), self.rail_agent(look, live, cx));
            let at = |x: f32| div().absolute().top(px(super::COLUMNS_TOP)).left(px(x)).w(px(rail)).h(px(height));
            let one = motion::present(one, "rail-left", target, arrival.config, (-14.0, 14.0));
            let two = motion::present(two, "rail-right", target, arrival.config, (14.0, 14.0));
            (at(left - RAIL_GAP - rail).child(one).into_any_element(), at(left + width + RAIL_GAP).child(two).into_any_element())
        });
        let card = div().absolute().top(px(super::COLUMNS_TOP)).left(px(left)).w(px(width)).h(px(height)).child(card).into_any_element();
        let (before, after) = rails.unzip();
        Some(div().absolute().inset_0().children(before).child(card).children(after).into_any_element())
    }

    /// Which harness is in use, as a badge in the header: its name, whether it is installed, and a
    /// click to choose another.
    fn harness_badge(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> AnyElement {
        let current = self.current_harness(cx);
        let installed = self.chat.sessions.harnesses().iter().find(|harness| harness.id == current).is_none_or(|harness| harness.installed);
        let running = self.data.agent.harness.is_some();
        let label = model::harness_name(&current);
        let badge = div()
            .id("chat-harness")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.0))
            .h(px(30.0))
            .px(px(11.0))
            .rounded_full()
            .border_2()
            .border_color(if running { look.accent.opacity(0.55) } else { faded(look.palette.fg, 0.16) })
            .bg(look.faint)
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover({
                let hover = look.track;
                move |badge| badge.bg(hover)
            })
            .focus_visible({
                let ring = look.fg;
                move |style| style.border_color(ring)
            })
            .role(Role::Button)
            .aria_label(SharedString::from(format!(
                "Agent in use: {label}{}. Choose another",
                if running {
                    ", running"
                } else if installed {
                    ""
                } else {
                    ", not installed"
                }
            )))
            .tooltip_show_delay(ui::TIP_DELAY)
            .tooltip(
                ui::Tip::new(label.clone())
                    .detail(if installed {
                        "Choose another agent, or another conversation"
                    } else {
                        "Not installed: choose another, or install it"
                    })
                    .build(),
            )
            .on_click(cx.listener(|host, _, _, cx| host.toggle_sessions(cx)))
            .child(div().size(px(8.0)).flex_none().rounded_full().bg(if !installed {
                look.warn
            } else if running {
                look.ok
            } else {
                look.muted.opacity(0.7)
            }))
            .child(SharedString::from(label));
        reachable(badge, self.handles.get("chat-harness", live, cx)).into_any_element()
    }

    /// Who it is, what it is doing, and the way to start over.
    fn chat_header(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> Div {
        let (_, line, mood) = model::agent_line(&self.data.agent);
        // The conversation's own name; which agent it is with is the badge's to say.
        let name = ain_core::features::cockpit::conversations::title_of(&self.data.agent.entries);
        let tint = match mood {
            Mood::Quiet => look.muted,
            Mood::Working => look.accent,
            Mood::Asking => look.warn,
            Mood::Wrong => look.hot,
        };
        let sheet = self.chat.slash.sheet;
        let extensions = icon_button(
            "chat-extensions",
            EXTENSIONS,
            if sheet { "Back to the conversation" } else { "Commands, skills and MCP servers" },
            32.0,
            !sheet,
            self.handles.get("chat-extensions", live, cx),
            look,
        )
        .aria_toggled(if sheet { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
        .on_click(cx.listener(|host, _, _, cx| host.toggle_extensions(cx)));
        let badge = self.harness_badge(look, live, cx);
        let started = !self.data.agent.entries.is_empty() || self.data.agent.harness.is_some() || self.data.agent.held.is_some();
        let new = icon_button("chat-new", NEW, "New chat", 32.0, true, self.handles.get("chat-new", live, cx), look)
            .when(!started, |button| button.opacity(0.4))
            .on_click(cx.listener(move |_, _, _, cx| {
                if started && let Err(e) = cx.global::<Ain>().services.cockpit.reset() {
                    eprintln!("ain: overview: couldn't start a new chat: {e}");
                }
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.0))
            .h(px(64.0))
            .px(px(20.0))
            .border_b_1()
            .border_color(faded(look.palette.fg, 0.08))
            .child(
                // Whose chat it is, which is also the way to another agent or conversation.
                reachable(
                    div()
                        .id("chat-agent")
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .h(px(48.0))
                        .px(px(6.0))
                        .rounded(px(12.0))
                        .border_2()
                        .border_color(gpui_kit::transparent_black())
                        .cursor_pointer()
                        .hover({
                            let hover = look.faint;
                            move |agent| agent.bg(hover)
                        })
                        .focus_visible({
                            let ring = look.fg;
                            move |style| style.border_color(ring)
                        })
                        .role(Role::Button)
                        .aria_label("Agents and conversations")
                        .aria_toggled(if self.chat.sessions.sheet { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
                        .on_click(cx.listener(|host, _, _, cx| host.toggle_sessions(cx)))
                        .child(
                            div()
                                .size(px(34.0))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .bg(look.accent_soft)
                                .child(ui::icon(model::Panel::Agent.icon()).size(px(17.0)).text_color(look.accent)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(15.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(SharedString::from(name)),
                                        )
                                        .child(ui::icon(CHEVRON).size(px(12.0)).text_color(look.muted)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .text_size(px(12.0))
                                        .text_color(look.muted)
                                        .child(div().size(px(7.0)).flex_none().rounded_full().bg(tint))
                                        .child(div().truncate().child(SharedString::from(line))),
                                ),
                        ),
                    self.handles.get("chat-agent", live, cx),
                ),
            )
            .child(badge)
            .child(extensions)
            .child(new)
    }

    /// What was said, from the top: the empty chat offers a few things to ask.
    fn chat_conversation(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        if self.chat.sessions.sheet {
            return self.sessions_view(look, live, cx);
        }
        if self.chat.slash.sheet {
            return self.extensions_view(look, cx);
        }
        let view = self.data.agent.clone();
        let mut rows: Vec<AnyElement> = Vec::new();
        let empty = view.entries.is_empty() && matches!(view.phase, Phase::Idle);
        if empty {
            rows.push(self.chat_empty(look, live, cx));
        }
        for (at, entry) in view.entries.iter().enumerate() {
            rows.push(match entry {
                Entry::User { text } => user_message(text, look).into_any_element(),
                Entry::Agent { text } => self.agent_message(at, text, look, live, cx).into_any_element(),
                Entry::Tool { title, status, .. } => tool_call(title, *status, look).into_any_element(),
                Entry::Plan { steps } => plan(steps, look).into_any_element(),
                Entry::Note { text } => note(text, look).into_any_element(),
            });
        }
        match &view.phase {
            Phase::Starting => rows.push(working(format!("Starting {}…", model::agent_line(&view).0), look).into_any_element()),
            Phase::Thinking => rows.push(working("Working on it…".into(), look).into_any_element()),
            Phase::Asking { ask } => rows.push(self.chat_ask(ask, look, live, cx).into_any_element()),
            Phase::Missing { harness, install } => rows.push(self.chat_missing(harness, install, look, live, cx).into_any_element()),
            Phase::Failed { message } => rows.push(self.chat_failed(message, look, live, cx).into_any_element()),
            Phase::Idle => {}
        }
        div()
            .id("chat-conversation")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .px(px(20.0))
            .py(px(18.0))
            .overflow_y_scroll()
            .track_scroll(&self.chat.list)
            .role(Role::Log)
            .aria_label("Conversation")
            .children(rows)
    }

    /// The chat before anything was said: what it is for, and a few things to start with.
    fn chat_empty(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> AnyElement {
        let suggestions = model::SUGGESTIONS.into_iter().enumerate().map(|(at, text)| {
            let focus = self.handles.get(&format!("chat-suggest:{at}"), live, cx);
            let chip = div()
                .id(("chat-suggest", at))
                .px(px(14.0))
                .py(px(9.0))
                .rounded_full()
                .border_1()
                .border_color(faded(look.palette.fg, 0.14))
                .bg(look.faint)
                .text_size(px(13.0))
                .cursor_pointer()
                .hover({
                    let hover = look.track;
                    move |chip| chip.bg(hover)
                })
                .focus_visible({
                    let ring = look.fg;
                    move |style| style.border_color(ring)
                })
                .role(Role::Button)
                .aria_label(text)
                .on_click(cx.listener(move |host, _, _, cx| host.ask(text, cx)))
                .child(text);
            reachable(chip, focus)
        });
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .py(px(24.0))
            .child(
                div()
                    .size(px(52.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(look.accent_soft)
                    .child(ui::icon(model::Panel::Agent.icon()).size(px(24.0)).text_color(look.accent)),
            )
            .child(div().text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD).child("Ask your agent"))
            .child(
                div()
                    .max_w(px(420.0))
                    .text_center()
                    .text_size(px(13.0))
                    .text_color(look.muted)
                    .child(format!("Type below, or hold {} and say it. It asks before it changes anything.", KEYS.talk)),
            )
            .child(div().mt(px(8.0)).flex().flex_wrap().justify_center().gap(px(8.0)).children(suggestions))
            .into_any_element()
    }

    /// The agent's answer, as Markdown, with a button to copy it.
    fn agent_message(&mut self, at: usize, text: &str, look: &Look, live: bool, cx: &mut Context<Self>) -> Div {
        let copied = self.chat.copied.is_some_and(|(what, _)| what == Copied::Reply(at));
        let source = text.to_string();
        let copy = div()
            .id(("chat-copy", at))
            .h(px(24.0))
            .px(px(8.0))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .rounded(px(7.0))
            .border_2()
            .border_color(gpui_kit::transparent_black())
            .text_size(px(11.5))
            .text_color(look.muted)
            .cursor_pointer()
            .hover({
                let hover = look.track;
                move |copy| copy.bg(hover)
            })
            .focus_visible({
                let ring = look.fg;
                move |style| style.border_color(ring)
            })
            .role(Role::Button)
            .aria_label("Copy the answer")
            .on_click(cx.listener(move |host, _, _, cx| host.copy(source.clone(), Copied::Reply(at), cx)))
            .child(ui::icon(if copied { CHECK } else { COPY }).size(px(12.0)).text_color(look.muted))
            .child(if copied { "Copied" } else { "Copy" });
        let copy = reachable(copy, self.handles.get(&format!("chat-copy:{at}"), live, cx));
        div()
            .flex()
            .flex_none()
            .gap(px(10.0))
            .child(
                div()
                    .size(px(26.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(look.accent_soft)
                    .child(ui::icon(model::Panel::Agent.icon()).size(px(13.0)).text_color(look.accent)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(prose().text_color(look.fg).child(TextView::markdown(("chat-reply", at), text.to_string()).selectable(true)))
                    .child(div().flex().child(copy)),
            )
    }

    /// The agent's request for a yes, among what was said: refusing is where the keyboard starts.
    fn chat_ask(&mut self, ask: &Ask, look: &Look, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, always) = (ask.id, ask.name.is_some());
        let how = match ask.confirm {
            Confirm::VoiceOrClick => "Say oui or non, or click.",
            Confirm::Click => "This one sends, deletes or is unknown: click to allow it.",
        };
        let title = if ask.title.is_empty() { "A tool".to_string() } else { ask.title.clone() };
        let handles = |name: &str, host: &mut Self, cx: &mut Context<Self>| host.handles.get(name, live, cx);
        let refuse = handles("chat-refuse", self, cx);
        let allow = handles("chat-allow", self, cx);
        let forever = handles("chat-always", self, cx);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(10.0))
            .p(px(14.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(faded(look.palette.warn, 0.45))
            .bg(faded(look.palette.warn, 0.10))
            .id("chat-ask")
            .role(Role::Group)
            .aria_label("The agent asks for your answer")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::icon(WARNING).size(px(16.0)).text_color(look.warn))
                    .child(
                        div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(format!("Allow “{title}”?"))),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.0))
                            .text_color(look.muted)
                            .child(SharedString::from(kind_line(ask, self.data.now))),
                    ),
            )
            .child(div().text_size(px(12.5)).text_color(look.muted).child(how))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(button("chat-refuse", "Refuse", false, refuse, look).on_click(move |_, _, cx| cockpit::answer(cx, id, false)))
                    .child(button("chat-allow", "Allow", true, allow, look).on_click(move |_, _, cx| cockpit::answer(cx, id, true)))
                    .children(always.then(|| {
                        button("chat-always", "Always allow", false, forever, look).on_click(move |_, _, cx| cockpit::always(cx, id))
                    })),
            )
    }

    /// The harness isn't installed: the command that installs it, to copy.
    fn chat_missing(&mut self, harness: &str, install: &str, look: &Look, live: bool, cx: &mut Context<Self>) -> Div {
        let copied = self.chat.copied.is_some_and(|(what, _)| what == Copied::Command);
        let command = install.to_string();
        let copy = button(
            "chat-copy-install",
            if copied { "Copied" } else { "Copy the command" },
            false,
            self.handles.get("chat-copy-install", live, cx),
            look,
        )
        .on_click(cx.listener(move |host, _, _, cx| host.copy(command.clone(), Copied::Command, cx)));
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(10.0))
            .p(px(14.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(faded(look.palette.fg, 0.14))
            .bg(look.faint)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(SharedString::from(format!("{} isn't installed", model::harness_name(harness)))),
            )
            .child(div().text_size(px(12.5)).text_color(look.muted).child("Install it, then ask again:"))
            .child(
                div()
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(look.track)
                    .font_family("Consolas")
                    .text_size(px(12.5))
                    .child(SharedString::from(install.to_string())),
            )
            .child(div().flex().child(copy))
    }

    /// The harness stopped: what it said, and the last request to ask again.
    fn chat_failed(&mut self, message: &str, look: &Look, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let again = model::last_prompt(&self.data.agent).map(str::to_string);
        let retry = again.map(|text| {
            button("chat-retry", "Try again", true, self.handles.get("chat-retry", live, cx), look)
                .on_click(cx.listener(move |host, _, _, cx| host.ask(&text, cx)))
        });
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(10.0))
            .p(px(14.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(faded(look.palette.hot, 0.45))
            .bg(faded(look.palette.hot, 0.10))
            .id("chat-failed")
            .role(Role::Alert)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::icon(CROSS).size(px(16.0)).text_color(look.hot))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("It stopped")),
            )
            .child(div().text_size(px(12.5)).text_color(look.muted).child(SharedString::from(message.to_string())))
            .children(retry.map(|retry| div().flex().child(retry)))
    }

    /// The line over the field when the voice has something to say, and the field itself.
    fn chat_composer(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> Div {
        let view = &self.data.agent;
        let busy = model::busy(view);
        let listening = matches!(view.voice, Voice::Listening { .. });
        let voice = (!matches!(view.voice, Voice::Off)).then(|| status_text(&view.phase, KEYS, &view.voice));
        let typed = !self.chat.input.read(cx).value().trim().is_empty();
        let mic = icon_button(
            "chat-talk",
            MIC,
            if listening { "Stop listening" } else { "Talk to the agent" },
            34.0,
            !listening,
            self.handles.get("chat-talk", live, cx),
            look,
        )
        .when(listening, |mic| mic.bg(look.accent_soft))
        .on_click(cx.listener(|_, _, _, cx| {
            if let Err(e) = cx.global::<Ain>().services.cockpit.talk(Command::Toggle) {
                eprintln!("ain: overview: couldn't talk to the agent: {e}");
            }
        }));
        let slash = icon_button("chat-slash", SLASH, "Commands and skills", 34.0, true, self.handles.get("chat-slash", live, cx), look)
            .aria_keyshortcuts("/")
            .on_click(cx.listener(|host, _, window, cx| host.open_palette(window, cx)));
        let palette = self.palette_view(look, cx);
        let hint = self.command_hint(cx);
        let ready = typed && !busy;
        let accent = look.accent;
        let send = if busy {
            let stop = div()
                .id("chat-stop")
                .size(px(34.0))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(gpui_kit::transparent_black())
                .bg(look.track)
                .hover({
                    let hover = look.hover;
                    move |stop| stop.bg(hover)
                })
                .focus_visible({
                    let ring = look.fg;
                    move |style| style.border_color(ring)
                })
                .cursor_pointer()
                .role(Role::Button)
                .aria_label("Stop the agent")
                .on_click(cx.listener(|_, _, _, cx| {
                    let _ = cx.global::<Ain>().services.cockpit.cancel();
                }))
                .child(ui::icon(STOP).size(px(16.0)).text_color(look.fg));
            reachable(stop, self.handles.get("chat-stop", live, cx))
        } else {
            let send = div()
                .id("chat-send")
                .size(px(34.0))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(gpui_kit::transparent_black())
                .bg(if ready { look.accent } else { look.track })
                .when(ready, |send| send.hover(move |send| send.bg(accent.opacity(0.85))).cursor_pointer())
                .focus_visible({
                    let ring = look.fg;
                    move |style| style.border_color(ring)
                })
                .role(Role::Button)
                .aria_label("Send")
                .aria_keyshortcuts("Enter")
                .on_click(cx.listener(|host, _, window, cx| host.send_typed(window, cx)))
                .child(ui::icon(SEND).size(px(16.0)).text_color(if ready { look.on_accent } else { look.muted }));
            reachable(send, self.handles.get("chat-send", live && ready, cx))
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(8.0))
            .px(px(16.0))
            .pt(px(10.0))
            .pb(px(16.0))
            .border_t_1()
            .border_color(faded(look.palette.fg, 0.08))
            .children(palette)
            .children(voice.map(|voice| div().px(px(4.0)).text_size(px(12.0)).text_color(look.muted).child(SharedString::from(voice))))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(6.0))
                    .pl(px(14.0))
                    .pr(px(6.0))
                    .py(px(6.0))
                    .rounded(px(18.0))
                    .border_1()
                    .border_color(faded(look.palette.fg, 0.14))
                    .bg(look.faint)
                    .child(
                        div().flex_1().min_w_0().py(px(5.0)).child(
                            Textarea::new(&self.chat.input)
                                .appearance(false)
                                .bordered(false)
                                .text_size(px(14.0))
                                .text_color(look.fg)
                                .disabled(!live)
                                .aria_label("Message your agent"),
                        ),
                    )
                    .child(slash)
                    .child(mic)
                    .child(send),
            )
            .child(div().px(px(4.0)).text_size(px(11.5)).text_color(look.muted).truncate().child(SharedString::from(match hint {
                Some(hint) => hint,
                None if busy => "Stop it to ask something else.".to_string(),
                None => "Enter sends, Shift+Enter starts a line, / lists commands and skills.".to_string(),
            })))
    }
}

/// What the user asked: on the right, in the accent's tint.
fn user_message(text: &str, look: &Look) -> Div {
    div().flex().flex_none().justify_end().child(
        prose()
            .max_w(relative(0.82))
            .px(px(14.0))
            .py(px(9.0))
            .rounded(px(16.0))
            .rounded_br(px(5.0))
            .bg(look.accent_soft)
            .border_1()
            .border_color(look.accent.opacity(0.35))
            .child(SharedString::from(text.to_string())),
    )
}

/// A tool call, on a line: how far it is, then what it does.
fn tool_call(title: &str, status: ToolStatus, look: &Look) -> Div {
    let (glyph, tint) = match status {
        ToolStatus::Pending => (RING, look.muted),
        ToolStatus::Running => (ARC, look.accent),
        ToolStatus::Done => (CHECK, look.ok),
        ToolStatus::Failed => (CROSS, look.hot),
    };
    let title = SharedString::from(if title.is_empty() { "Tool".to_string() } else { title.to_string() });
    let line = if status == ToolStatus::Running {
        ShimmerText::new(title).into_any_element()
    } else {
        div().truncate().when(status == ToolStatus::Failed, |line| line.text_color(look.hot)).child(title).into_any_element()
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .pl(px(36.0))
        .text_size(px(12.5))
        .text_color(look.muted)
        .child(ui::icon(glyph).size(px(13.0)).text_color(tint))
        .child(div().flex_1().min_w_0().child(line))
}

/// Something AiN says in the conversation: centred and quiet, between the lines of the agent's.
fn note(text: &str, look: &Look) -> Div {
    div().flex().flex_none().justify_center().child(
        div()
            .max_w(relative(0.86))
            .px(px(12.0))
            .py(px(5.0))
            .rounded_full()
            .border_1()
            .border_color(faded(look.palette.fg, 0.10))
            .text_size(px(12.0))
            .text_color(look.muted)
            .child(SharedString::from(text.to_string())),
    )
}

/// The plan the agent follows: its steps, those done struck through.
fn plan(steps: &[Step], look: &Look) -> Stateful<Div> {
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(6.0))
        .ml(px(36.0))
        .p(px(12.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(faded(look.palette.fg, 0.10))
        .bg(look.faint)
        .id("chat-plan")
        .role(Role::List)
        .aria_label("Plan")
        .child(ui::eyebrow("PLAN", look))
        .children(steps.iter().map(|step| {
            div()
                .flex()
                .items_start()
                .gap(px(8.0))
                .text_size(px(13.0))
                .line_height(px(19.0))
                .child(div().pt(px(3.0)).child(ui::icon(if step.done { CHECK } else { RING }).size(px(13.0)).text_color(if step.done {
                    look.ok
                } else {
                    look.muted
                })))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(step.done, |text| text.line_through().text_color(look.muted))
                        .child(SharedString::from(step.text.clone())),
                )
        }))
}

/// The agent at work: what it is doing, shimmering.
fn working(what: String, look: &Look) -> Stateful<Div> {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .pl(px(36.0))
        .text_size(px(13.0))
        .text_color(look.muted)
        .id("chat-working")
        .role(Role::Status)
        .child(div().size(px(8.0)).flex_none().rounded_full().bg(look.accent))
        .child(ShimmerText::new(SharedString::from(what)))
}
