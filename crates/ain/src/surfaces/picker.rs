//! The clipboard history in the popup: search, arrows, Enter or Alt+number to paste, Esc to close.

use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use ain_core::features::clipboard::Clip;
use gpui_kit::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window,
    component::input::{Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp},
    div,
    prelude::FluentBuilder,
    px,
};

use super::{Surfaces, digit, popup};
use crate::{
    app::Ain,
    ui::{self, Look, faded},
    widgets::clipboard::{Thumbs, ago, describe, mark},
};

/// The command this view answers.
pub const COMMAND: &str = "clipboard.history";
/// Alt+1…9 picks directly.
const QUICK: usize = 9;
/// How much of a clip a row shows, over its two lines.
const PREVIEW: usize = 160;

const SEARCH: &str = r#"<circle cx="7" cy="7" r="4.5"/><path d="M10.5 10.5L14 14"/>"#;

/// Clips whose text (for an image, "image" and its size) contains every word of the query,
/// whatever the case, in history order.
pub fn matching(clips: &[Clip], query: &str) -> Vec<Clip> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    clips
        .iter()
        .filter(|clip| {
            let text = if clip.image.is_some() { describe(clip, PREVIEW) } else { clip.text.clone() }.to_lowercase();
            words.iter().all(|word| text.contains(word))
        })
        .cloned()
        .collect()
}

/// The row `step` away from `index` in a list of `shown` rows, stopping at both ends.
pub fn stepped(index: usize, step: isize, shown: usize) -> usize {
    index.saturating_add_signed(step).min(shown.saturating_sub(1))
}

/// What the footer says of the list: "3 of 12".
pub fn count(shown: usize, all: usize) -> String {
    format!("{shown} of {all}")
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

pub struct Picker {
    search: Entity<InputState>,
    /// The history as read when the popup was shown, newest first.
    clips: Vec<Clip>,
    thumbs: Thumbs,
    /// Those the search keeps.
    shown: Vec<Clip>,
    /// The selected row of `shown`.
    index: usize,
    list: ScrollHandle,
}

impl Picker {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search your clipboard…"));
        cx.subscribe(&search, |picker: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                picker.filter(cx);
            }
        })
        .detach();
        // The colors and the "paste" option follow the settings.
        cx.observe_global::<Ain>(|_, cx| cx.notify()).detach();
        Self { search, clips: Vec::new(), thumbs: Thumbs::default(), shown: Vec::new(), index: 0, list: ScrollHandle::new() }
    }

    /// Starts over, each time the popup is shown: an empty search over the history as it is now.
    pub fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clips = cx.global::<Ain>().services.clipboard.items();
        self.thumbs.follow(&self.clips);
        self.search.update(cx, |search, cx| {
            search.set_value("", window, cx);
            search.focus(window, cx);
        });
        self.filter(cx);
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

    /// Puts the clip of row `index` back on the clipboard, text or image, hides the popup, then pastes into the app the user was in
    /// when the clipboard widget is set to.
    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(clip) = self.shown.get(index) else { return };
        let id = clip.id;
        let ain = cx.global::<Ain>();
        let (clipboard, paste) = (Arc::clone(&ain.services.clipboard), ain.settings.flag("clipboard", "paste", true));
        let previous = Arc::clone(&cx.default_global::<Surfaces>().previous);
        popup::hide(window, cx);
        // Off the main thread: another app may be holding the clipboard, and pasting waits for
        // the focus to settle.
        cx.background_spawn(async move {
            match clipboard.restore(id) {
                Ok(()) if paste => previous.paste(),
                Ok(()) => {}
                Err(e) => eprintln!("ain: couldn't copy the clip: {e}"),
            }
        })
        .detach();
    }

    /// Alt+1…9 picks a row directly; the other keys are the search field's.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let quick = digit(&keystroke.key).filter(|digit| keystroke.modifiers.alt && *digit <= QUICK);
        if let Some(digit) = quick {
            cx.stop_propagation();
            self.choose(digit - 1, window, cx);
        }
    }

    fn row(&self, index: usize, clip: &Clip, now: u64, look: &Look, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = index == self.index;
        // The shortcut shows on the selected row only, like a hint of what Enter does there.
        let quick = (selected && index < QUICK).then(|| div().child(SharedString::from(format!("Alt {}", index + 1))));
        let meta = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .text_size(px(11.0))
            .text_color(look.muted)
            .children(quick)
            .child(SharedString::from(ago(now.saturating_sub(clip.copied_at))));
        div()
            .id(("clip", index))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.0))
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(10.0))
            .when(selected, |row| row.bg(faded(look.palette.accent, 0.22)))
            .on_mouse_move(cx.listener(move |picker, _, _, cx| {
                if picker.index != index {
                    picker.select(index, cx);
                }
            }))
            .on_click(cx.listener(move |picker, _, window, cx| picker.choose(index, window, cx)))
            .child(mark(clip, &self.thumbs, look))
            .child(div().flex_1().min_w_0().line_clamp(2).text_ellipsis().child(SharedString::from(describe(clip, PREVIEW))))
            .child(meta)
    }
}

/// A key's name in the footer.
fn keycap(name: &'static str, look: &Look) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(px(18.0))
        .h(px(18.0))
        .mx(px(2.0))
        .px(px(4.0))
        .rounded(px(5.0))
        .text_size(px(10.5))
        .bg(faded(look.palette.fg, 0.09))
        .child(name)
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.thumbs.tidy(window);
        let look = Look::of(cx);
        let line = faded(look.palette.fg, 0.08);
        let paste = cx.global::<Ain>().settings.flag("clipboard", "paste", true);
        let now = now_ms();

        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .px(px(16.0))
            .py(px(9.0))
            .border_b_1()
            .border_color(line)
            .child(ui::icon(SEARCH).size(px(16.0)).text_color(look.muted))
            .child(div().flex_1().min_w_0().child(Input::new(&self.search).appearance(false).text_size(px(15.0)).text_color(look.fg)));

        let body = if self.shown.is_empty() {
            let why = if self.clips.is_empty() {
                "Nothing copied yet — copy some text or an image and it shows up here."
            } else {
                "Nothing matches."
            };
            div().flex_1().flex().items_center().justify_center().p(px(24.0)).text_color(look.muted).child(why).into_any_element()
        } else {
            let rows: Vec<_> = self.shown.iter().enumerate().map(|(index, clip)| self.row(index, clip, now, &look, cx)).collect();
            div()
                .id("clips")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .p(px(6.0))
                .overflow_y_scroll()
                .track_scroll(&self.list)
                .children(rows)
                .into_any_element()
        };

        let keys = div()
            .flex()
            .items_center()
            .gap(px(3.0))
            .child(keycap("↑", &look))
            .child(keycap("↓", &look))
            .child("Navigate")
            .child(keycap("↵", &look))
            .child(if paste { "Paste" } else { "Copy" })
            .child(keycap("Esc", &look))
            .child("Close");
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .px(px(14.0))
            .py(px(9.0))
            .border_t_1()
            .border_color(line)
            .text_size(px(11.5))
            .text_color(look.muted)
            .child(SharedString::from(count(self.shown.len(), self.clips.len())))
            .child(keys);

        // The search field keeps the focus, and has its own use for these keys: they are taken
        // on their way down to it.
        popup::sheet(&look, div().child(head).child(body).child(foot))
            .capture_action(cx.listener(|picker, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                picker.select(stepped(picker.index, -1, picker.shown.len()), cx);
            }))
            .capture_action(cx.listener(|picker, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                picker.select(stepped(picker.index, 1, picker.shown.len()), cx);
            }))
            .capture_action(cx.listener(|picker, _: &Enter, window, cx| {
                cx.stop_propagation();
                picker.choose(picker.index, window, cx);
            }))
            .capture_action(cx.listener(|_, _: &Escape, window, cx| {
                cx.stop_propagation();
                popup::hide(window, cx);
            }))
            .capture_key_down(cx.listener(Self::key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clips(texts: &[&str]) -> Vec<Clip> {
        texts.iter().zip(1..).map(|(text, id)| Clip { id, text: text.to_string(), image: None, copied_at: 0 }).collect()
    }

    fn texts(clips: &[Clip]) -> Vec<&str> {
        clips.iter().map(|clip| clip.text.as_str()).collect()
    }

    #[test]
    fn keeps_the_clips_holding_every_word_of_the_search() {
        let history = clips(&["Hello World", "hello there", "Goodbye world", "**/node_modules"]);
        assert_eq!(texts(&matching(&history, "")), ["Hello World", "hello there", "Goodbye world", "**/node_modules"]);
        assert_eq!(texts(&matching(&history, "   ")).len(), 4);
        assert_eq!(texts(&matching(&history, "hello")), ["Hello World", "hello there"]);
        // Every word, in any order and any case.
        assert_eq!(texts(&matching(&history, "WORLD hello")), ["Hello World"]);
        assert_eq!(texts(&matching(&history, " wor  o ")), ["Hello World", "Goodbye world"]);
        assert_eq!(texts(&matching(&history, "node_")), ["**/node_modules"]);
        assert!(matching(&history, "nothing").is_empty());
        assert!(matching(&[], "hello").is_empty());
    }

    #[test]
    fn finds_an_image_by_the_word_or_its_size() {
        use ain_core::features::clipboard::Picture;
        let mut history = clips(&["image of a cat", "hello"]);
        history.push(Clip {
            id: 9,
            text: String::new(),
            image: Some(Picture { width: 640, height: 480, thumb: String::new() }),
            copied_at: 0,
        });
        let ids = |query: &str| matching(&history, query).iter().map(|clip| clip.id).collect::<Vec<_>>();
        assert_eq!(ids("image"), [1, 9]);
        assert_eq!(ids("IMAGE 640"), [9]);
        assert_eq!(ids("480 ×"), [9]);
        assert_eq!(ids(""), [1, 2, 9]);
    }

    #[test]
    fn arrows_move_the_selection_and_stop_at_both_ends() {
        assert_eq!(stepped(0, 1, 5), 1);
        assert_eq!(stepped(4, 1, 5), 4);
        assert_eq!(stepped(2, -1, 5), 1);
        assert_eq!(stepped(0, -1, 5), 0);
        assert_eq!(stepped(0, 1, 0), 0);
        // A search that left fewer rows brings the selection back inside.
        assert_eq!(stepped(7, -1, 3), 2);
    }

    #[test]
    fn counts_what_the_search_keeps() {
        assert_eq!(count(3, 12), "3 of 12");
        assert_eq!(count(0, 0), "0 of 0");
    }
}
