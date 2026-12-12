//! What the middle of the overview is for: the dialogs a panel asks for. One at a time, over the
//! panels, which dim and stop answering meanwhile. Each says how it ended and the overview does
//! the rest: the clipboard history (pick a clip to paste), a new timer, and the agent's request
//! for a yes.

use ain_core::features::{
    clipboard::Clip,
    cockpit::{Ask, Confirm, Phase},
};
use gpui_kit::{
    AnimationExt, AnyElement, App, AppContext, Context, Div, Entity, EventEmitter, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, ScrollHandle, SharedString, SpringAnimation, StatefulInteractiveElement, Styled, Window,
    component::input::{Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp},
    div, hsla,
    prelude::FluentBuilder,
    px,
};

use super::{
    Dialog, Host, model, motion,
    panels::{Handles, button, disabled_button, icon_button},
};
use crate::{
    app::Ain,
    surfaces::picker::{count, matching, stepped},
    ui::{self, Look, color, faded},
    widgets::{
        clipboard::{Thumbs, ago, describe, mark},
        cockpit::seconds_left,
    },
};

const SEARCH: &str = r#"<circle cx="7" cy="7" r="4.5"/><path d="M10.5 10.5L14 14"/>"#;
const CLOSE: &str = r#"<path d="M4 4l8 8M12 4l-8 8"/>"#;
/// How much of a clip a row shows.
const PREVIEW: usize = 160;
/// How many rows the history shows before it scrolls.
const ROWS: f32 = 7.0;
/// The durations the new timer offers, in minutes.
const PRESETS: [u64; 6] = [5, 10, 15, 25, 45, 60];

/// How a dialog ended, said to the overview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    Cancel,
    /// Paste this clip of the history.
    Paste(u32),
    /// Count this many minutes down.
    Start(u64),
}

/// A dialog's frame: a title with its way out, the body, and a foot for the buttons.
fn frame(
    title: impl Into<SharedString>,
    width: f32,
    body: impl IntoElement,
    foot: impl IntoElement,
    close: impl IntoElement,
    look: &Look,
) -> Div {
    div()
        .occlude()
        .w(px(width))
        .flex()
        .flex_col()
        .rounded(px(16.0))
        .border_1()
        .border_color(faded(look.palette.fg, 0.14))
        .bg(color(look.palette.bg))
        .shadow_lg()
        .text_color(look.fg)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .h(px(56.0))
                .pl(px(24.0))
                .pr(px(12.0))
                .child(div().text_size(px(17.0)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
                .child(close),
        )
        .child(div().px(px(24.0)).pb(px(18.0)).flex().flex_col().gap(px(12.0)).child(body))
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .px(px(24.0))
                .py(px(14.0))
                .border_t_1()
                .border_color(faded(look.palette.fg, 0.10))
                .child(foot),
        )
}

/// The clipboard history, whole: a search over every clip, one to paste.
pub struct History {
    search: Entity<InputState>,
    clips: Vec<Clip>,
    thumbs: Thumbs,
    /// Those the search keeps.
    shown: Vec<Clip>,
    /// The selected row of `shown`.
    index: usize,
    list: ScrollHandle,
    handles: Handles,
}

impl EventEmitter<Done> for History {}

impl History {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search your clipboard…"));
        cx.subscribe(&search, |history: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                history.filter(cx);
            }
        })
        .detach();
        let clips = cx.global::<Ain>().services.clipboard.items();
        let mut thumbs = Thumbs::default();
        thumbs.follow(&clips);
        search.update(cx, |search, cx| search.focus(window, cx));
        let mut history =
            Self { search, shown: clips.clone(), clips, thumbs, index: 0, list: ScrollHandle::new(), handles: Handles::default() };
        history.filter(cx);
        history
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        self.shown = matching(&self.clips, &self.search.read(cx).value());
        self.select(0, cx);
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.index = index.min(self.shown.len().saturating_sub(1));
        self.list.scroll_to_item(self.index);
        cx.notify();
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(clip) = self.shown.get(index) {
            cx.emit(Done::Paste(clip.id));
        }
    }

    fn row(&self, index: usize, clip: &Clip, now: u64, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let selected = index == self.index;
        let text = SharedString::from(describe(clip, PREVIEW));
        div()
            .id(("clip", index))
            .min_h(px(model::ROW))
            .px(px(12.0))
            .py(px(6.0))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.0))
            .rounded(px(9.0))
            .cursor_pointer()
            .when(selected, |row| row.bg(faded(look.palette.accent, 0.22)))
            .role(gpui_kit::Role::ListBoxOption)
            .aria_label(text.clone())
            .aria_selected(selected)
            .on_mouse_move(cx.listener(move |history, _, _, cx| {
                if history.index != index {
                    history.select(index, cx);
                }
            }))
            .on_click(cx.listener(move |history, _, _, cx| history.choose(index, cx)))
            .child(mark(clip, &self.thumbs, look))
            .child(div().flex_1().min_w_0().line_clamp(2).child(text))
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.0))
                    .text_color(look.muted)
                    .child(SharedString::from(ago(now.saturating_sub(clip.copied_at)))),
            )
            .into_any_element()
    }
}

impl Render for History {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.thumbs.tidy(window);
        let look = Look::of(cx);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
        let search = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .h(px(40.0))
            .px(px(12.0))
            .rounded(px(10.0))
            .bg(look.faint)
            .child(ui::icon(SEARCH).size(px(16.0)).text_color(look.muted))
            .child(div().flex_1().min_w_0().child(Input::new(&self.search).appearance(false).text_size(px(14.0)).text_color(look.fg)));
        let body = if self.shown.is_empty() {
            let why = if self.clips.is_empty() {
                "Nothing copied yet. Copy some text or an image and it shows up here."
            } else {
                "Nothing matches."
            };
            div().h(px(96.0)).flex().items_center().justify_center().text_color(look.muted).child(why).into_any_element()
        } else {
            let rows: Vec<_> = self.shown.iter().enumerate().map(|(index, clip)| self.row(index, clip, now, &look, cx)).collect();
            div()
                .id("history-list")
                .max_h(px(ROWS * (model::ROW + 4.0)))
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(&self.list)
                .role(gpui_kit::Role::ListBox)
                .aria_label("Clipboard history")
                .children(rows)
                .into_any_element()
        };
        let paste = self.shown.get(self.index).map(|clip| clip.id);
        let foot = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.0))
                    .text_color(look.muted)
                    .child(SharedString::from(count(self.shown.len(), self.clips.len()))),
            )
            .child(
                button("history-cancel", "Cancel", false, self.handles.get("history-cancel", true, cx), &look)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Done::Cancel))),
            )
            .child(if paste.is_some() {
                button("history-paste", "Paste", true, self.handles.get("history-paste", true, cx), &look)
                    .on_click(cx.listener(|history, _, _, cx| history.choose(history.index, cx)))
                    .into_any_element()
            } else {
                disabled_button("history-paste", "Paste", &look).into_any_element()
            });
        let close = icon_button("history-close", CLOSE, "Close", 32.0, true, self.handles.get("history-close", true, cx), &look)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Done::Cancel)));
        // The search field keeps the focus, and has its own use for these keys: they are taken on their way down to it.
        frame("Clipboard history", 520.0, div().flex().flex_col().gap(px(10.0)).child(search).child(body), foot, close, &look)
            .capture_action(cx.listener(|history, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                history.select(stepped(history.index, -1, history.shown.len()), cx);
            }))
            .capture_action(cx.listener(|history, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                history.select(stepped(history.index, 1, history.shown.len()), cx);
            }))
            .capture_action(cx.listener(|history, _: &Enter, _, cx| {
                cx.stop_propagation();
                history.choose(history.index, cx);
            }))
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.stop_propagation();
                cx.emit(Done::Cancel);
            }))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(Done::Cancel);
                }
            }))
    }
}

/// A new countdown: a few durations to take at once, or one typed.
pub struct NewTimer {
    input: Entity<InputState>,
    /// What is typed, in minutes, if it is a duration.
    typed: Option<u64>,
    handles: Handles,
}

impl EventEmitter<Done> for NewTimer {}

impl NewTimer {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("12 min, 1 h 30…"));
        cx.subscribe(&input, |timer: &mut Self, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                timer.typed = model::minutes_in(&input.read(cx).value());
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |input, cx| input.focus(window, cx));
        Self { input, typed: None, handles: Handles::default() }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if let Some(minutes) = self.typed {
            cx.emit(Done::Start(minutes));
        }
    }
}

impl Render for NewTimer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let typed = !self.input.read(cx).value().trim().is_empty();
        let presets = PRESETS.chunks(3).map(|row| {
            div().flex().gap(px(8.0)).children(row.iter().map(|&minutes| {
                button(
                    ("preset", minutes as usize),
                    format!("{minutes} min"),
                    false,
                    self.handles.get(&format!("preset:{minutes}"), true, cx),
                    &look,
                )
                .flex_1()
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Done::Start(minutes))))
            }))
        });
        let (hint, hint_color) = match (self.typed, typed) {
            (Some(minutes), _) => (format!("{} counted down", minutes_text(minutes)), look.muted),
            (None, true) => ("Not a duration: try 12, 90 min or 1 h 30".to_string(), look.hot),
            (None, false) => ("Or type one: 12, 90 min, 1 h 30".to_string(), look.muted),
        };
        let body = div().flex().flex_col().gap(px(14.0)).child(div().flex().flex_col().gap(px(8.0)).children(presets)).child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .h(px(40.0))
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .rounded(px(10.0))
                        .bg(look.faint)
                        .child(div().flex_1().child(Input::new(&self.input).appearance(false).text_size(px(14.0)).text_color(look.fg))),
                )
                .child(div().text_size(px(12.0)).text_color(hint_color).child(SharedString::from(hint))),
        );
        let foot = div()
            .flex()
            .gap(px(8.0))
            .child(
                button("timer-cancel", "Cancel", false, self.handles.get("timer-cancel", true, cx), &look)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Done::Cancel))),
            )
            .child(if self.typed.is_some() {
                button("timer-start", "Start", true, self.handles.get("timer-start", true, cx), &look)
                    .on_click(cx.listener(|timer, _, _, cx| timer.start(cx)))
                    .into_any_element()
            } else {
                disabled_button("timer-start", "Start", &look).into_any_element()
            });
        let close = icon_button("timer-close", CLOSE, "Close", 32.0, true, self.handles.get("timer-close", true, cx), &look)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Done::Cancel)));
        frame("New timer", 420.0, body, foot, close, &look)
            .capture_action(cx.listener(|timer, _: &Enter, _, cx| {
                cx.stop_propagation();
                timer.start(cx);
            }))
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.stop_propagation();
                cx.emit(Done::Cancel);
            }))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(Done::Cancel);
                }
            }))
    }
}

/// 90 → "1 h 30 min", 45 → "45 min", 120 → "2 h".
pub fn minutes_text(minutes: u64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// What the agent's request says: the tool call, how to answer it, and how long it waits.
fn request(ask: &Ask, now: u64, look: &Look) -> Div {
    let how = match ask.confirm {
        Confirm::VoiceOrClick => "A click here, or a spoken yes",
        Confirm::Click => "A click here only",
    };
    let row = |name: &'static str, value: SharedString| {
        div()
            .flex()
            .gap(px(12.0))
            .child(div().w(px(72.0)).flex_none().text_color(look.muted).child(name))
            .child(div().flex_1().min_w_0().child(value))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(look.faint)
                .font_family("Consolas")
                .text_size(px(13.0))
                .child(SharedString::from(ask.title.clone())),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .text_size(px(13.0))
                .child(row("Kind", SharedString::from(ask.kind.clone())))
                .child(row("Answer", how.into()))
                .child(row("Waits", SharedString::from(format!("Refused on its own in {}", model::countdown(seconds_left(ask, now)))))),
        )
}

impl Host {
    /// The dialog over a scrim that takes the clicks beside it, arriving (or leaving) with a spring.
    pub(super) fn dialog_layer(&mut self, dialog: &Dialog, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let content = match dialog {
            Dialog::History(history) => history.clone().into_any_element(),
            Dialog::Timer(timer) => timer.clone().into_any_element(),
            Dialog::Permission => self.permission(look, cx),
        };
        let target = if self.dialog_open { 1.0 } else { 0.0 };
        let config = if self.dialog_open { motion::ARRIVE } else { motion::LEAVE };
        let placed = motion::present(div().occlude().child(content), "dialog", target, config, (0.0, 16.0));
        div()
            .id("scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|host, _, window, cx| host.close_dialog(window, cx)))
            .child(placed)
            // What is behind goes dark rather than see-through: the panels keep their own colors.
            .with_spring("scrim", SpringAnimation::new(motion::GLIDE).to(target).from(0.0), |scrim, value| {
                scrim.bg(hsla(0.62, 0.25, 0.03, 0.62 * motion::clamped(value)))
            })
            .into_any_element()
    }

    fn permission(&mut self, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let ask = match &self.data.agent.phase {
            Phase::Asking { ask } => ask.clone(),
            // Answered meanwhile: the dialog is on its way out, with what it last said gone.
            _ => return div().w(px(460.0)).h(px(120.0)).rounded(px(16.0)).bg(color(look.palette.bg)).into_any_element(),
        };
        let (id, always) = (ask.id, ask.name.clone());
        let who = model::agent_line(&self.data.agent).0;
        let answer = move |allow: bool| {
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = cx.global::<Ain>().services.cockpit.answer(id, allow);
            }
        };
        let body = request(&ask, self.data.now, look);
        let foot = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(div().flex_1())
            .child(button("refuse", "Refuse", false, self.handles.get("refuse", true, cx), look).on_click(answer(false)))
            .children(always.map(|_| {
                button("always", "Always allow", false, self.handles.get("always", true, cx), look).on_click(move |_, _, cx| {
                    let _ = cx.global::<Ain>().services.cockpit.always(id);
                })
            }))
            .child(button("allow", "Allow", true, self.handles.get("allow", true, cx), look).on_click(answer(true)));
        let close = icon_button(
            "permission-close",
            CLOSE,
            "Close without answering",
            32.0,
            true,
            self.handles.get("permission-close", true, cx),
            look,
        )
        .on_click(cx.listener(|host, _, window, cx| host.close_dialog(window, cx)));
        frame(format!("{who} wants your answer"), 460.0, body, foot, close, look).into_any_element()
    }
}
