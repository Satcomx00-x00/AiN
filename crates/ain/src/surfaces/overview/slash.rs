//! The chat's commands: typing `/` lists what the harness in use can be told, as it says it itself
//! (the commands it lists to the cockpit as they change, with its skills and its MCP servers'
//! prompts among them) and as its own files say it has before it has started or between two
//! lists (`discover`). A command is given by sending its text, so a harness's new commands are
//! offered and run with nothing in AiN knowing them. The files are read again every few seconds
//! while the chat is up, and when something is typed after the slash, so a skill installed meanwhile
//! shows with nothing restarted. The extensions sheet lists the same, and the MCP servers.

use ain_core::features::cockpit::{
    Slash, SlashKind,
    discover::{self, Discovery},
};
use gpui_kit::{
    Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Role, ScrollHandle, SharedString, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder, px,
};

use super::{Host, model};
use crate::{
    app::Ain,
    ui::{Look, faded},
};

/// How often the files are read again while the chat is up, in milliseconds.
const RESCAN_EVERY: u64 = 5_000;
/// The most commands the list offers at once, and how tall it is.
const MOST_OFFERED: usize = 60;
const LIST_HEIGHT: f32 = 288.0;
const ROW: f32 = 36.0;

/// The commands in play: what was found on the computer, and what the user is choosing from.
pub struct Slashes {
    found: Discovery,
    /// When the files were last read, in Unix milliseconds, and whether a reading is under way.
    scanned: u64,
    scanning: bool,
    /// The row chosen in the list.
    choice: usize,
    /// The text the list was put away for with Escape: it stays away until that changes.
    dismissed: Option<String>,
    list: ScrollHandle,
    /// The extensions sheet is up in place of the conversation.
    pub(super) sheet: bool,
    sheet_list: ScrollHandle,
}

impl Default for Slashes {
    fn default() -> Self {
        Self {
            found: Discovery::default(),
            scanned: 0,
            scanning: false,
            choice: 0,
            dismissed: None,
            list: ScrollHandle::new(),
            sheet: false,
            sheet_list: ScrollHandle::new(),
        }
    }
}

impl Slashes {
    /// How many MCP servers the harness is set up with, as last read.
    pub(super) fn servers(&self) -> usize {
        self.found.servers.len()
    }
}

/// What a kind of command is called in the list; nothing for an ordinary command.
fn kind_label(kind: SlashKind) -> Option<&'static str> {
    match kind {
        SlashKind::Command => None,
        SlashKind::Skill => Some("skill"),
        SlashKind::Mcp => Some("mcp"),
    }
}

impl Host {
    /// What was typed in the field.
    fn typed(&self, cx: &gpui_kit::App) -> String {
        self.chat.input.read(cx).value().to_string()
    }

    /// Reads what the harness has on this computer again, off the main thread, unless it was read a
    /// moment ago; says so only when it changed.
    pub(super) fn rescan(&mut self, force: bool, cx: &mut Context<Self>) {
        let now = super::now_ms();
        let slash = &mut self.chat.slash;
        if slash.scanning || (!force && now.saturating_sub(slash.scanned) < RESCAN_EVERY) {
            return;
        }
        slash.scanning = true;
        let cockpit = cx.global::<Ain>().services.cockpit.clone();
        let reading = cx.background_executor().spawn(async move { cockpit.discover() });
        cx.spawn(async move |host, cx| {
            let found = reading.await;
            let _ = host.update(cx, |host, cx| {
                let slash = &mut host.chat.slash;
                slash.scanning = false;
                slash.scanned = super::now_ms();
                if slash.found != found {
                    slash.found = found;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Everything the user can type after the slash: what the running harness listed, and what its
    /// files say it has besides.
    pub(super) fn slash_commands(&self) -> Vec<Slash> {
        let (view, found) = (&self.data.agent, &self.chat.slash.found);
        // What the harness listed is its own: not another one's, kept from before.
        let same = found.harness.is_empty() || view.commands_harness.as_deref().is_none_or(|harness| harness == found.harness);
        discover::merge(if same { &view.commands } else { &[] }, &found.commands)
    }

    /// The commands the text so far asks for, while it is a slash and a name being typed.
    fn palette(&self, cx: &gpui_kit::App) -> Option<Vec<Slash>> {
        let typed = self.typed(cx);
        if !typed.starts_with('/') || typed.contains(char::is_whitespace) || self.chat.slash.dismissed.as_deref() == Some(typed.as_str()) {
            return None;
        }
        let commands = self.slash_commands();
        let fits: Vec<Slash> = discover::matching(&typed, &commands).into_iter().take(MOST_OFFERED).cloned().collect();
        (!fits.is_empty()).then_some(fits)
    }

    /// The text changed: the choice starts again, a list put away comes back once it is not the
    /// text it was put away for, and a slash has the files read again at once.
    pub(super) fn typed_changed(&mut self, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        let slash = &mut self.chat.slash;
        slash.choice = 0;
        if slash.dismissed.as_ref().is_some_and(|text| *text != typed) {
            slash.dismissed = None;
        }
        if typed.starts_with('/') {
            self.rescan(false, cx);
        }
        cx.notify();
    }

    /// Puts `/name ` in the field, ready for what the command takes.
    fn complete(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.chat.slash.sheet = false;
        self.chat.sessions.sheet = false;
        self.chat.input.update(cx, |input, cx| input.set_value(format!("/{name} "), window, cx));
        self.chat.slash.dismissed = None;
        self.focus_chat(window, cx);
        cx.notify();
    }

    /// The arrow keys, while the list is up: false when it isn't and they are the field's own.
    pub(super) fn palette_step(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let Some(fits) = self.palette(cx) else { return false };
        let slash = &mut self.chat.slash;
        slash.choice = if down { (slash.choice + 1).min(fits.len() - 1) } else { slash.choice.saturating_sub(1) };
        slash.list.scroll_to_item(slash.choice);
        cx.notify();
        true
    }

    /// Enter, while the list is up: takes the chosen command, unless it is already what was typed,
    /// which is then sent. False when it isn't up or has nothing to take.
    pub(super) fn palette_accept(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(fits) = self.palette(cx) else { return false };
        let chosen = &fits[self.chat.slash.choice.min(fits.len() - 1)];
        if self.typed(cx).trim_start_matches('/').eq_ignore_ascii_case(&chosen.name) {
            return false;
        }
        let name = chosen.name.clone();
        self.complete(&name, window, cx);
        true
    }

    /// Escape, while the list is up: puts it away until something else is typed.
    pub(super) fn palette_dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        if self.palette(cx).is_none() {
            return false;
        }
        self.chat.slash.dismissed = Some(self.typed(cx));
        cx.notify();
        true
    }

    /// The `/` button: starts a command in the field, and the list with it.
    pub(super) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat.slash.sheet = false;
        self.chat.sessions.sheet = false;
        self.chat.slash.dismissed = None;
        if self.typed(cx).trim().is_empty() {
            self.chat.input.update(cx, |input, cx| input.set_value("/", window, cx));
        }
        self.rescan(true, cx);
        self.focus_chat(window, cx);
        cx.notify();
    }

    /// The extensions button: the sheet of everything the harness has, or back to the conversation.
    pub(super) fn toggle_extensions(&mut self, cx: &mut Context<Self>) {
        self.chat.slash.sheet = !self.chat.slash.sheet;
        if self.chat.slash.sheet {
            self.chat.sessions.sheet = false;
            self.rescan(true, cx);
        }
        cx.notify();
    }

    /// What the field says about the command typed, once it is a whole name and a space: what it takes.
    pub(super) fn command_hint(&self, cx: &gpui_kit::App) -> Option<String> {
        let typed = self.typed(cx);
        let rest = typed.strip_prefix('/')?;
        let (name, _) = rest.split_once(char::is_whitespace)?;
        let commands = self.slash_commands();
        let command = commands.iter().find(|command| command.name.eq_ignore_ascii_case(name))?;
        let takes = command.hint.as_deref().map(|hint| format!(" {hint}")).unwrap_or_default();
        Some(if command.description.is_empty() {
            format!("/{}{takes}", command.name)
        } else {
            format!("/{}{takes}  ·  {}", command.name, command.description)
        })
    }

    /// The list over the field: the commands that fit, one chosen, each with what it does.
    pub(super) fn palette_view(&mut self, look: &Look, cx: &mut Context<Self>) -> Option<gpui_kit::Stateful<Div>> {
        let fits = self.palette(cx)?;
        let chosen = self.chat.slash.choice.min(fits.len() - 1);
        let rows: Vec<_> =
            fits.iter().enumerate().map(|(at, command)| self.command_row(("slash", at), command, at == chosen, look, cx)).collect();
        Some(
            div()
                .id("chat-commands")
                .flex()
                .flex_col()
                .flex_none()
                .max_h(px(LIST_HEIGHT))
                .p(px(4.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(faded(look.palette.fg, 0.14))
                .bg(look.faint)
                .overflow_y_scroll()
                .track_scroll(&self.chat.slash.list)
                .role(Role::ListBox)
                .aria_label("Commands")
                .children(rows),
        )
    }

    /// A command in a list: its name, what kind it is when that isn't plain, and what it does.
    fn command_row(
        &self,
        id: (&'static str, usize),
        command: &Slash,
        chosen: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let name = command.name.clone();
        let hover = look.track;
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .h(px(ROW))
            .px(px(12.0))
            .rounded(px(9.0))
            .cursor_pointer()
            .when(chosen, |row| row.bg(look.accent_soft))
            .hover(move |row| row.bg(hover))
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(format!("/{}", command.name)))
            .aria_selected(chosen)
            .on_click(cx.listener(move |host, _, window, cx| host.complete(&name, window, cx)))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(13.0))
                    .child(SharedString::from(format!("/{}", command.name))),
            )
            .children(kind_label(command.kind).map(|label| {
                div()
                    .flex_none()
                    .px(px(6.0))
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(faded(look.palette.fg, 0.16))
                    .text_size(px(10.0))
                    .text_color(look.muted)
                    .child(label)
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.5))
                    .text_color(look.muted)
                    .child(SharedString::from(command.description.clone())),
            )
            .children(
                command
                    .hint
                    .clone()
                    .map(|hint| div().flex_none().text_size(px(11.5)).text_color(look.muted.opacity(0.8)).child(SharedString::from(hint))),
            )
    }

    /// Everything the harness has, in place of the conversation: its commands, its skills and the MCP
    /// servers it is set up with, as it says and as its files say.
    pub(super) fn extensions_view(&mut self, look: &Look, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let commands = self.slash_commands();
        let found = &self.chat.slash.found;
        let name = if found.harness.is_empty() { "the agent".to_string() } else { model::harness_name(&found.harness) };
        let servers = found.servers.clone();
        let (plain, skills): (Vec<_>, Vec<_>) = commands.iter().partition(|command| command.kind != SlashKind::Skill);
        let section = |title: String, note: &'static str, rows: Vec<gpui_kit::AnyElement>| {
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(8.0))
                        .pb(px(4.0))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(title)))
                        .child(div().text_size(px(12.0)).text_color(look.muted).child(note)),
                )
                .children(rows)
        };
        let command_rows = |list: &[&Slash], cx: &mut Context<Self>| -> Vec<gpui_kit::AnyElement> {
            list.iter()
                .enumerate()
                .map(|(at, command)| self.command_row(("extension", at), command, false, look, cx).into_any_element())
                .collect()
        };
        let mut commands_rows = command_rows(&plain, cx);
        if commands_rows.is_empty() {
            commands_rows.push(empty_line("None yet: the agent lists its own once it starts.", look));
        }
        let mut skills_rows = command_rows(&skills, cx);
        if skills_rows.is_empty() {
            skills_rows.push(empty_line("No skill installed.", look));
        }
        let mut server_rows: Vec<gpui_kit::AnyElement> = servers
            .iter()
            .map(|server| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.0))
                    .h(px(ROW))
                    .px(px(12.0))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(13.0))
                            .child(SharedString::from(server.name.clone())),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(px(6.0))
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(faded(look.palette.fg, 0.16))
                            .text_size(px(10.0))
                            .text_color(look.muted)
                            .child(if server.remote { "remote" } else { "local" }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(look.muted)
                            .child(SharedString::from(server.detail.clone())),
                    )
                    .into_any_element()
            })
            .collect();
        if server_rows.is_empty() {
            server_rows.push(empty_line("No MCP server in its configuration.", look));
        }
        div()
            .id("chat-extensions")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .px(px(20.0))
            .py(px(18.0))
            .overflow_y_scroll()
            .track_scroll(&self.chat.slash.sheet_list)
            .role(Role::Group)
            .aria_label("Extensions")
            .child(div().text_size(px(12.5)).text_color(look.muted).child(SharedString::from(format!(
                "What {name} has on this computer. It lists its own commands when it starts and each time they change, and its files are read again every few seconds: a skill installed now shows here, and in the commands you type, without restarting anything. Choose one to put it in the field."
            ))))
            .child(section(format!("Commands · {}", plain.len()), "slash commands", commands_rows))
            .child(section(format!("Skills · {}", skills.len()), "also given with a slash", skills_rows))
            .child(section(format!("MCP servers · {}", servers.len()), "from its configuration; it starts them itself", server_rows))
    }
}

fn empty_line(text: &'static str, look: &Look) -> gpui_kit::AnyElement {
    div().px(px(12.0)).h(px(ROW)).flex().items_center().text_size(px(12.5)).text_color(look.muted).child(text).into_any_element()
}
