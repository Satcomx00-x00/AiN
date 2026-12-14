//! The chat's conversations and its agent, on one sheet: the harnesses to choose between, a new chat,
//! and the conversations kept on this computer, each to take up again where it was left (in its own
//! harness, through the session the harness still has if it does, else a new one that is told what
//! was said). The cockpit keeps them as they go (`cockpit::conversations`), and the last one comes
//! back by itself when the app starts, when the agent fails or when its session idles away.

use ain_core::{
    features::cockpit::{Harness, conversations::Summary, harnesses},
    settings,
};
use gpui_kit::{
    AnyElement, App, BorrowAppContext, ClipboardItem, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Role,
    ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use super::{
    Host, model,
    panels::{button, icon_button, reachable},
};
use crate::{
    app::Ain,
    config::Settings,
    ui::{Look, faded},
    widgets::{clipboard::ago, cockpit::META},
};

/// How often the list is read again while the sheet is up, in milliseconds.
const RELOAD_EVERY: u64 = 3_000;
const ROW: f32 = 56.0;
const TRASH: &str = r#"<path d="M3.5 4.5h9M6.5 4.5V3h3v1.5M5 4.5l.5 8.5h5l.5-8.5"/>"#;
const CHECK: &str = r#"<path d="M3.5 8.5l3 3 6-7"/>"#;

/// The sheet and what it holds.
pub struct Sessions {
    /// The sheet is up in place of the conversation.
    pub(super) sheet: bool,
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
    scroll: ScrollHandle,
}

impl Default for Sessions {
    fn default() -> Self {
        Self {
            sheet: false,
            list: Vec::new(),
            harnesses: Vec::new(),
            read_at: 0,
            reading: false,
            install: None,
            forgetting: None,
            copied: false,
            scroll: ScrollHandle::new(),
        }
    }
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

    /// The agent's button: the sheet of agents and conversations, or back to the conversation.
    pub(super) fn toggle_sessions(&mut self, cx: &mut Context<Self>) {
        let open = !self.chat.sessions.sheet;
        self.chat.sessions.sheet = open;
        self.chat.sessions.forgetting = None;
        if open {
            self.chat.slash.sheet = false;
            self.reload_sessions(true, cx);
        }
        cx.notify();
    }

    /// Back to the conversation, the keyboard in its field.
    fn leave_sessions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat.sessions.sheet = false;
        self.chat.sessions.forgetting = None;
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
    pub(super) fn switch_harness(&mut self, harness: &Harness, window: &mut Window, cx: &mut Context<Self>) {
        if !harness.installed {
            self.chat.sessions.install = Some(harness.id.clone());
            self.chat.sessions.copied = false;
            cx.notify();
            return;
        }
        let id = harness.id.clone();
        // Saved as the user's choice, which the cockpit follows: another harness is another conversation.
        crate::app::save(cx, |settings| settings.set_option(META.id, "harness", serde_json::json!(id)));
        self.leave_sessions(window, cx);
    }

    /// Starts afresh, in the harness in use.
    pub(super) fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = cx.global::<Ain>().services.cockpit.reset() {
            eprintln!("ain: overview: couldn't start a new chat: {e}");
        }
        self.leave_sessions(window, cx);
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
        self.leave_sessions(window, cx);
    }

    /// Forgets a conversation, on the second click; the one shown is closed with it.
    fn forget_conversation(&mut self, summary: &Summary, cx: &mut Context<Self>) {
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

    /// The sheet, in place of the conversation.
    pub(super) fn sessions_view(&mut self, look: &Look, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = model::busy(&self.data.agent);
        let current = self.current_harness(cx);
        let held = (self.data.agent.held.clone(), self.data.agent.held_id.clone());
        let harnesses = self.chat.sessions.harnesses.clone();
        let list = self.chat.sessions.list.clone();
        let install = self.chat.sessions.install.clone().and_then(|id| harnesses.iter().find(|harness| harness.id == id).cloned());
        let now = super::now_ms();

        // The agents, as chips: the one in use is checked, one not installed says how to be.
        let chips: Vec<AnyElement> = harnesses
            .iter()
            .enumerate()
            .map(|(at, harness)| {
                let chosen = harness.id == current;
                let picked = harness.clone();
                let chip = div()
                    .id(("agent", at))
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .h(px(34.0))
                    .px(px(14.0))
                    .rounded_full()
                    .border_2()
                    .border_color(if chosen { look.accent } else { faded(look.palette.fg, 0.14) })
                    .bg(if chosen { look.accent_soft } else { look.faint })
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .when(!harness.installed, |chip| chip.text_color(look.muted))
                    .when(busy, |chip| chip.opacity(0.5))
                    .cursor_pointer()
                    .focus_visible({
                        let ring = look.fg;
                        move |style| style.border_color(ring)
                    })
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
                    .when(!busy && !chosen, |chip| {
                        chip.on_click(cx.listener(move |host, _, window, cx| host.switch_harness(&picked, window, cx)))
                    })
                    .child(div().size(px(7.0)).flex_none().rounded_full().bg(if harness.installed {
                        look.ok
                    } else {
                        look.muted.opacity(0.5)
                    }))
                    .child(SharedString::from(harness.label.clone()))
                    .when(chosen, |chip| chip.child(crate::ui::icon(CHECK).size(px(13.0)).text_color(look.accent)));
                reachable(chip, self.handles.get(&format!("agent:{}", harness.id), live && !busy && !chosen, cx)).into_any_element()
            })
            .collect();

        // How to install the one a click found missing.
        let how = install.map(|harness| {
            let (command, copied) = (harness.install.clone(), self.chat.sessions.copied);
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(12.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(faded(look.palette.fg, 0.14))
                .bg(look.faint)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(format!("{} isn't installed", harness.label))))
                .child(
                    div()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(look.track)
                        .font_family("Consolas")
                        .text_size(px(12.5))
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

        let new_chat = button("chat-new-chat", "New chat", true, self.handles.get("chat-new-chat", live && !busy, cx), look)
            .when(busy, |button| button.opacity(0.5))
            .when(!busy, |button| button.on_click(cx.listener(|host, _, window, cx| host.new_chat(window, cx))));

        let rows: Vec<AnyElement> = list
            .iter()
            .enumerate()
            .map(|(at, summary)| {
                let shown = held.0.as_deref() == Some(summary.harness.as_str()) && held.1.as_deref() == Some(summary.id.as_str());
                let confirming = self.chat.sessions.forgetting.as_ref() == Some(&(summary.harness.clone(), summary.id.clone()));
                let (opened, forgotten) = (summary.clone(), summary.clone());
                let label = model::harness_name(&summary.harness);
                let meta = format!(
                    "{label} · {} message{} · {}",
                    summary.messages,
                    if summary.messages == 1 { "" } else { "s" },
                    when(now, summary.updated)
                );
                let open = div()
                    .id(("conversation", at))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(2.0))
                    .pl(px(14.0))
                    .cursor_pointer()
                    .focus_visible({
                        let ring = look.fg;
                        move |style| style.border_color(ring)
                    })
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!("{}, {meta}", summary.title)))
                    .when(!busy, |row| row.on_click(cx.listener(move |host, _, window, cx| host.open_conversation(&opened, window, cx))))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .child(SharedString::from(summary.title.clone())),
                    )
                    .child(div().truncate().text_size(px(12.0)).text_color(look.muted).child(SharedString::from(meta)));
                let open = reachable(open, self.handles.get(&format!("conversation:{at}"), live && !busy, cx));
                let forget = if confirming {
                    button(("forget", at), "Forget it?", false, self.handles.get(&format!("forget:{at}"), live, cx), look)
                        .on_click(cx.listener(move |host, _, _, cx| host.forget_conversation(&forgotten, cx)))
                        .into_any_element()
                } else {
                    icon_button(
                        ("forget", at),
                        TRASH,
                        "Forget this conversation",
                        32.0,
                        true,
                        self.handles.get(&format!("forget:{at}"), live, cx),
                        look,
                    )
                    .on_click(cx.listener(move |host, _, _, cx| host.forget_conversation(&forgotten, cx)))
                    .into_any_element()
                };
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.0))
                    .h(px(ROW))
                    .pr(px(8.0))
                    .rounded(px(12.0))
                    .when(shown, |row| row.bg(look.accent_soft))
                    .hover({
                        let hover = look.track;
                        move |row| row.bg(hover)
                    })
                    .child(open)
                    .children(shown.then(|| {
                        div()
                            .flex_none()
                            .px(px(7.0))
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(look.accent.opacity(0.6))
                            .text_size(px(10.0))
                            .text_color(look.accent)
                            .child("open")
                    }))
                    .child(forget)
                    .into_any_element()
            })
            .collect();

        div()
            .id("chat-sessions")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .px(px(20.0))
            .py(px(18.0))
            .overflow_y_scroll()
            .track_scroll(&self.chat.sessions.scroll)
            .role(Role::Group)
            .aria_label("Agents and conversations")
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Agent"))
                    .child(div().text_size(px(12.5)).text_color(look.muted).child(if busy {
                        "Stop the agent to choose another one or another conversation."
                    } else {
                        "Choosing another starts a new chat with it. The conversation you leave is kept below."
                    }))
                    .child(div().flex().flex_wrap().gap(px(8.0)).children(chips))
                    .children(how),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pb(px(4.0))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(SharedString::from(format!("Conversations · {}", list.len()))),
                            )
                            .child(new_chat),
                    )
                    .children(if rows.is_empty() {
                        vec![
                            div()
                                .px(px(4.0))
                                .text_size(px(12.5))
                                .text_color(look.muted)
                                .child("None yet: what you ask is kept here, and comes back after a restart.")
                                .into_any_element(),
                        ]
                    } else {
                        rows
                    }),
            )
    }
}

/// How long ago a conversation was last touched.
fn when(now: u64, then: u64) -> String {
    let since = ago(now.saturating_sub(then));
    if since == "now" { "just now".into() } else { format!("{since} ago") }
}
