//! The chat's agent and conversations: which agent is in use and the others to choose between (a
//! dropdown under the badge in the header), and the conversations kept on this computer, each to be
//! taken up again where it was left (in its own agent, through the session the harness still has if
//! it does, else a new one that is told what was said). The cockpit keeps them as they go
//! (`cockpit::conversations`), and the last one comes back by itself when the app starts, when the
//! agent fails or when its session idles away. The list itself is the rail beside the chat
//! (`rails.rs`), or, where the window has no room for a rail, a dropdown under the conversation's
//! title.

use ain_core::{
    features::cockpit::{Harness, conversations::Summary, harnesses},
    settings,
};
use gpui_kit::{
    AnyElement, App, BorrowAppContext, ClipboardItem, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use super::{
    Host, model,
    panels::{button, reachable},
};
use crate::{
    app::Ain,
    config::Settings,
    ui::{self, Look, color, faded},
    widgets::cockpit::META,
};

/// How often the list is read again while the chat is up, in milliseconds.
const RELOAD_EVERY: u64 = 3_000;
const ROW: f32 = 40.0;
const CHECK: &str = r#"<path d="M3.5 8.5l3 3 6-7"/>"#;

/// The dropdown that is open under the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    /// The agents, to choose between.
    Agents,
    /// The conversations, where the window has no rail for them.
    Conversations,
}

/// What the chat knows of the conversations and the agents.
#[derive(Default)]
pub struct Sessions {
    menu: Option<Menu>,
    list: Vec<Summary>,
    harnesses: Vec<Harness>,
    /// When it was last read, in Unix milliseconds, and whether a reading is under way.
    read_at: u64,
    reading: bool,
    /// The harness whose install command is shown, after a click on one that isn't installed.
    install: Option<String>,
    /// The conversation whose forgetting waits for a second click: its harness and id.
    forgetting: Option<(String, String)>,
    copied: bool,
}

impl Sessions {
    /// The conversations kept, the latest first, as last read.
    pub(super) fn list(&self) -> &[Summary] {
        &self.list
    }

    /// The harnesses, as last read.
    pub(super) fn harnesses(&self) -> &[Harness] {
        &self.harnesses
    }

    pub(super) fn menu(&self) -> Option<Menu> {
        self.menu
    }

    /// Puts the dropdown away.
    pub(super) fn close_menu(&mut self) {
        self.menu = None;
        self.install = None;
        self.forgetting = None;
    }

    /// Whether `summary` is the conversation open, given the harness and id the cockpit holds.
    pub(super) fn is_open(summary: &Summary, held: &(Option<String>, Option<String>)) -> bool {
        held.0.as_deref() == Some(summary.harness.as_str()) && held.1.as_deref() == Some(summary.id.as_str())
    }

    pub(super) fn forgetting(&self, summary: &Summary) -> bool {
        self.forgetting.as_ref() == Some(&(summary.harness.clone(), summary.id.clone()))
    }
}

impl Host {
    /// Reads the conversations kept and the harnesses installed again, off the main thread, unless
    /// they were read a moment ago; says so only when something changed.
    pub(super) fn reload_sessions(&mut self, force: bool, cx: &mut Context<Self>) {
        let now = super::now_ms();
        let sessions = &mut self.chat.sessions;
        if sessions.reading || (!force && now.saturating_sub(sessions.read_at) < RELOAD_EVERY) {
            return;
        }
        sessions.reading = true;
        let cockpit = cx.global::<Ain>().services.cockpit.clone();
        let reading = cx.background_executor().spawn(async move { (cockpit.conversations(), harnesses()) });
        cx.spawn(async move |host, cx| {
            let (list, found) = reading.await;
            let _ = host.update(cx, |host, cx| {
                let sessions = &mut host.chat.sessions;
                sessions.reading = false;
                sessions.read_at = super::now_ms();
                if sessions.list != list || sessions.harnesses != found {
                    (sessions.list, sessions.harnesses) = (list, found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Opens the dropdown, or puts it away when it is the one that is open.
    pub(super) fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        let open = self.chat.sessions.menu != Some(menu);
        self.chat.sessions.close_menu();
        if open {
            self.chat.sessions.menu = Some(menu);
            self.chat.slash.sheet = false;
            self.reload_sessions(true, cx);
        }
        cx.notify();
    }

    /// Back to the conversation, the keyboard in its field.
    fn leave_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat.sessions.close_menu();
        self.chat.list.scroll_to_bottom();
        self.focus_chat(window, cx);
        cx.notify();
    }

    /// The harness the next prompt is asked of: the one running or holding the conversation, else
    /// the one chosen, else the first installed.
    pub(super) fn current_harness(&self, cx: &App) -> String {
        let view = &self.data.agent;
        view.harness
            .clone()
            .or_else(|| view.held.clone())
            .or_else(|| cx.global::<Ain>().settings.text(META.id, "harness").filter(|id| !id.is_empty()).map(str::to_owned))
            .or_else(|| self.chat.sessions.harnesses.iter().find(|harness| harness.installed).map(|harness| harness.id.clone()))
            .unwrap_or_else(|| "claude".into())
    }

    /// Chooses another harness: a new chat with it. The conversation that was open is kept in the
    /// list. One that isn't installed says how to install it instead.
    fn switch_harness(&mut self, harness: &Harness, window: &mut Window, cx: &mut Context<Self>) {
        if !harness.installed {
            self.chat.sessions.install = Some(harness.id.clone());
            self.chat.sessions.copied = false;
            cx.notify();
            return;
        }
        let id = harness.id.clone();
        // Saved as the user's choice, which the cockpit follows: another harness is another conversation.
        crate::app::save(cx, |settings| settings.set_option(META.id, "harness", serde_json::json!(id)));
        self.leave_menu(window, cx);
    }

    /// Starts afresh, in the harness in use.
    pub(super) fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = cx.global::<Ain>().services.cockpit.reset() {
            eprintln!("ain: overview: couldn't start a new chat: {e}");
        }
        self.leave_menu(window, cx);
    }

    /// Takes a kept conversation up again, in its own harness.
    pub(super) fn open_conversation(&mut self, summary: &Summary, window: &mut Window, cx: &mut Context<Self>) {
        let cockpit = cx.global::<Ain>().services.cockpit.clone();
        if let Err(e) = cockpit.open(&summary.harness, &summary.id) {
            eprintln!("ain: overview: couldn't open the conversation: {e}");
            return;
        }
        // The cockpit chose its harness in the saved settings itself: the app takes them in, or its
        // next save would forget it.
        let core = cx.global::<Ain>().services.core.clone();
        let saved = Settings::parse(&settings::current(&core));
        cx.update_global::<Ain, _>(|ain, _| ain.apply(saved));
        self.leave_menu(window, cx);
    }

    /// Forgets a conversation, on the second click; the one shown is closed with it.
    pub(super) fn forget_conversation(&mut self, summary: &Summary, cx: &mut Context<Self>) {
        let key = (summary.harness.clone(), summary.id.clone());
        if self.chat.sessions.forgetting.as_ref() != Some(&key) {
            self.chat.sessions.forgetting = Some(key);
            cx.notify();
            return;
        }
        self.chat.sessions.forgetting = None;
        let cockpit = cx.global::<Ain>().services.cockpit.clone();
        let shown = self.data.agent.held_id.as_deref() == Some(summary.id.as_str())
            && self.data.agent.held.as_deref() == Some(summary.harness.as_str());
        let (harness, id) = key;
        let forgetting = cx.background_executor().spawn(async move {
            if let Err(e) = cockpit.forget(&harness, &id) {
                eprintln!("ain: overview: couldn't forget the conversation: {e}");
            }
            if shown {
                let _ = cockpit.reset();
            }
        });
        cx.spawn(async move |host, cx| {
            forgetting.await;
            let _ = host.update(cx, |host, cx| host.reload_sessions(true, cx));
        })
        .detach();
        cx.notify();
    }

    /// The dropdown open under the header, over a backdrop that puts it away when it is clicked.
    pub(super) fn menu_layer(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.chat.sessions.menu?;
        let body = match menu {
            Menu::Agents => self.agents_menu(look, live, cx).into_any_element(),
            Menu::Conversations => self.conversations_menu(look, live, cx).into_any_element(),
        };
        let backdrop = div().id("chat-menu-backdrop").absolute().inset_0().on_click(cx.listener(|host, _, _, cx| {
            host.chat.sessions.close_menu();
            cx.notify();
        }));
        let at = match menu {
            // Under the badge, which sits left of the two buttons at the end of the header.
            Menu::Agents => div().absolute().top(px(58.0)).right(px(100.0)),
            Menu::Conversations => div().absolute().top(px(58.0)).left(px(16.0)),
        };
        Some(div().absolute().inset_0().child(backdrop).child(at.child(body)).into_any_element())
    }

    /// The dropdown's frame.
    fn menu_frame(&self, id: &'static str, width: f32, look: &Look) -> Stateful<Div> {
        div()
            .id(id)
            .occlude()
            .w(px(width))
            .max_h(px(480.0))
            .flex()
            .flex_col()
            .p(px(6.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(faded(look.palette.fg, 0.16))
            .bg(color(look.palette.bg))
            .shadow_lg()
            .overflow_y_scroll()
            .role(Role::Menu)
    }

    /// The agents to choose between: the one in use is checked, one not installed says how to be.
    fn agents_menu(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = model::busy(&self.data.agent);
        let current = self.current_harness(cx);
        let harnesses = self.chat.sessions.harnesses.clone();
        let install = self.chat.sessions.install.clone().and_then(|id| harnesses.iter().find(|harness| harness.id == id).cloned());
        let rows: Vec<AnyElement> = harnesses
            .iter()
            .enumerate()
            .map(|(at, harness)| {
                let chosen = harness.id == current;
                let picked = harness.clone();
                let row = div()
                    .id(("agent", at))
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .h(px(ROW))
                    .px(px(12.0))
                    .rounded(px(9.0))
                    .border_2()
                    .border_color(gpui_kit::transparent_black())
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .when(chosen, |row| row.bg(look.accent_soft))
                    .when(!harness.installed, |row| row.text_color(look.muted))
                    .when(busy && !chosen, |row| row.opacity(0.5))
                    .hover({
                        let hover = look.track;
                        move |row| row.bg(hover)
                    })
                    .focus_visible({
                        let ring = look.fg;
                        move |style| style.border_color(ring)
                    })
                    .cursor_pointer()
                    .role(Role::MenuItem)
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
                    .on_click(cx.listener(move |host, _, window, cx| {
                        if picked.id == host.current_harness(cx) {
                            host.chat.sessions.close_menu();
                            cx.notify();
                        } else if !model::busy(&host.data.agent) {
                            host.switch_harness(&picked, window, cx);
                        }
                    }))
                    .child(div().size(px(8.0)).flex_none().rounded_full().bg(if harness.installed {
                        look.ok
                    } else {
                        look.muted.opacity(0.5)
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(SharedString::from(harness.label.clone())))
                    .children(chosen.then(|| ui::icon(CHECK).size(px(14.0)).text_color(look.accent)))
                    .children((!harness.installed).then(|| div().flex_none().text_size(px(11.0)).child("not installed")));
                reachable(row, self.handles.get(&format!("agent:{}", harness.id), live && (!busy || chosen), cx)).into_any_element()
            })
            .collect();
        // How to install the one a click found missing.
        let how = install.map(|harness| {
            let (command, copied) = (harness.install.clone(), self.chat.sessions.copied);
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .m(px(6.0))
                .p(px(10.0))
                .rounded(px(10.0))
                .bg(look.faint)
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(format!("{} isn't installed", harness.label))),
                )
                .child(
                    div()
                        .p(px(8.0))
                        .rounded(px(7.0))
                        .bg(look.track)
                        .font_family("Consolas")
                        .text_size(px(11.5))
                        .child(SharedString::from(harness.install.clone())),
                )
                .child(
                    div().flex().child(
                        button(
                            "agent-copy",
                            if copied { "Copied" } else { "Copy the command" },
                            false,
                            self.handles.get("agent-copy", live, cx),
                            look,
                        )
                        .on_click(cx.listener(move |host, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(command.clone()));
                            host.chat.sessions.copied = true;
                            cx.notify();
                        })),
                    ),
                )
        });
        self.menu_frame("chat-agents-menu", 280.0, look)
            .aria_label("Agent")
            .child(div().px(px(12.0)).pt(px(6.0)).pb(px(4.0)).text_size(px(11.5)).text_color(look.muted).child(if busy {
                "Stop the agent to choose another."
            } else {
                "A new chat starts with the one you choose."
            }))
            .children(rows)
            .children(how)
    }

    /// The conversations, in a dropdown, where the window has no room for the rail.
    fn conversations_menu(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let list = self.chat.sessions.list.clone();
        let held = (self.data.agent.held.clone(), self.data.agent.held_id.clone());
        let now = super::now_ms();
        let rows: Vec<AnyElement> =
            list.iter().enumerate().map(|(at, summary)| self.conversation_row(at, summary, &held, now, live, look, cx)).collect();
        self.menu_frame("chat-conversations-menu", 360.0, look).aria_label("Conversations").children(if rows.is_empty() {
            vec![
                div()
                    .px(px(12.0))
                    .py(px(10.0))
                    .text_size(px(12.5))
                    .text_color(look.muted)
                    .child("None yet: what you ask is kept here.")
                    .into_any_element(),
            ]
        } else {
            rows
        })
    }
}
