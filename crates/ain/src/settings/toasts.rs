//! Toasts in the window's bottom-right corner: what went wrong (kept until closed, its first line
//! up front, the rest — a traceback, say — folded away, with a code and a way to copy it all) or a
//! short note that goes by itself.

use std::time::Duration;

use gpui_kit::{
    App, ClipboardItem, Context, Div, FontWeight, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    component::ActiveTheme, div, px,
};
use jiff::Timestamp;

use super::Settings;
use crate::{app::Ain, ui};

const CLOSE: &str = r#"<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>"#;

/// More than this many at once, the oldest goes.
pub const MAX_TOASTS: usize = 4;
/// How long a note stays.
pub const NOTE: Duration = Duration::from_secs(4);
/// How long Copy says it copied before it reads Copy again.
pub const COPIED: Duration = Duration::from_secs(2);
/// The widest the stack gets, and the room it leaves around it, in px.
const WIDTH: f32 = 380.0;
const MARGIN: f32 = 16.0;

/// A problem: what failed, why (as the system said it), and a short code to quote when asking for help.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub title: String,
    pub message: String,
    pub code: &'static str,
}

/// The line worth reading at a glance, and whatever follows it.
pub fn split_message(message: &str) -> (String, String) {
    let mut lines = message.trim().split('\n');
    let first = lines.next().unwrap_or_default().trim();
    let rest = lines.collect::<Vec<_>>().join("\n");
    (first.strip_suffix(':').unwrap_or(first).to_string(), rest.trim_start_matches('\n').trim_end().to_string())
}

/// What Copy puts on the clipboard: enough to paste into a bug report.
pub fn problem_text(problem: &Problem, at: Timestamp) -> String {
    format!("[{}] {}\n{}\n{at:.3}", problem.code, problem.title, problem.message)
}

/// How wide the stack is in a window `window` px wide.
pub fn width(window: f32) -> f32 {
    WIDTH.min(window - 2.0 * MARGIN).max(0.0)
}

/// What a toast holds under its title.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Note,
    Problem {
        problem: Problem,
        at: Timestamp,
        /// The traceback shows.
        open: bool,
        /// Copy just copied.
        copied: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub id: usize,
    /// Two toasts saying the same have the same key: the newer takes the older's place.
    key: String,
    pub title: SharedString,
    pub kind: Kind,
}

/// The toasts on screen, oldest first.
#[derive(Debug, Default)]
pub struct Toasts {
    shown: Vec<Toast>,
    made: usize,
}

impl Toasts {
    fn add(&mut self, key: String, title: String, kind: Kind) -> usize {
        self.made += 1;
        self.shown.retain(|toast| toast.key != key);
        self.shown.push(Toast { id: self.made, key, title: title.into(), kind });
        let over = self.shown.len().saturating_sub(MAX_TOASTS);
        self.shown.drain(..over);
        self.made
    }

    /// Shows a short note; the caller closes it after `NOTE`, by the id given.
    pub fn note(&mut self, text: impl Into<String>) -> usize {
        let text = text.into();
        self.add(format!("note\n{text}"), text, Kind::Note)
    }

    /// Shows a problem until it's closed; the same one again (same code and words) only once.
    pub fn problem(&mut self, problem: Problem, at: Timestamp) -> usize {
        let key = format!("{}\n{}\n{}", problem.code, problem.title, problem.message);
        self.add(key, problem.title.clone(), Kind::Problem { problem, at, open: false, copied: false })
    }

    pub fn close(&mut self, id: usize) {
        self.shown.retain(|toast| toast.id != id);
    }

    pub fn shown(&self) -> &[Toast] {
        &self.shown
    }

    /// Opens or folds a problem's traceback.
    pub fn toggle(&mut self, id: usize) {
        if let Some(Kind::Problem { open, .. }) = self.kind_mut(id) {
            *open = !*open;
        }
    }

    /// Says that a problem was copied, or no longer says so. Gives what to copy.
    pub fn set_copied(&mut self, id: usize, now: bool) -> Option<String> {
        let Some(Kind::Problem { problem, at, copied, .. }) = self.kind_mut(id) else { return None };
        *copied = now;
        Some(problem_text(problem, *at))
    }

    fn kind_mut(&mut self, id: usize) -> Option<&mut Kind> {
        self.shown.iter_mut().find(|toast| toast.id == id).map(|toast| &mut toast.kind)
    }
}

impl Settings {
    /// Says something short, for a few seconds: what a change just did.
    pub(super) fn say(&mut self, text: SharedString, cx: &mut Context<Self>) {
        let id = self.toasts.note(text.to_string());
        cx.notify();
        self.close_later(id, NOTE, cx);
    }

    /// Says what went wrong, until it is closed.
    pub(super) fn warn(&mut self, problem: Problem, cx: &mut Context<Self>) {
        self.toasts.problem(problem, Timestamp::now());
        cx.notify();
    }

    fn close_later(&mut self, id: usize, after: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |settings, cx| {
            cx.background_executor().timer(after).await;
            _ = settings.update(cx, |settings, cx| {
                settings.toasts.close(id);
                cx.notify();
            });
        })
        .detach();
    }

    fn copy(&mut self, id: usize, cx: &mut Context<Self>) {
        let Some(text) = self.toasts.set_copied(id, true) else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        cx.notify();
        cx.spawn(async move |settings, cx| {
            cx.background_executor().timer(COPIED).await;
            _ = settings.update(cx, |settings, cx| {
                settings.toasts.set_copied(id, false);
                cx.notify();
            });
        })
        .detach();
    }

    /// A quiet text button of a toast's foot.
    fn action(id: (&'static str, usize), label: &'static str, cx: &App) -> gpui_kit::Stateful<Div> {
        let (muted, foreground) = (cx.theme().muted_foreground, cx.theme().foreground);
        div()
            .id(id)
            .flex_none()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(muted)
            .cursor_pointer()
            .hover(move |action| action.text_color(foreground))
            .child(label)
    }

    fn toast(&self, toast: &Toast, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (border, popover, foreground, muted, hover) =
            (theme.border, theme.popover, theme.foreground, theme.muted_foreground, theme.secondary);
        let palette = cx.global::<Ain>().palette;
        let id = toast.id;
        let tone = if toast.kind == Kind::Note { palette.ok } else { palette.hot };
        let close = (toast.kind != Kind::Note).then(|| {
            div()
                .id(("toast-close", id))
                .size(px(22.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.0))
                .cursor_pointer()
                .hover(move |close| close.bg(hover))
                .on_click(cx.listener(move |settings, _, _, cx| {
                    settings.toasts.close(id);
                    cx.notify();
                }))
                .child(ui::icon(CLOSE).size(px(13.0)).text_color(muted))
        });
        let head = div()
            .flex()
            .items_center()
            .gap(px(9.0))
            .min_h(px(18.0))
            .child(div().size(px(7.0)).flex_none().rounded_full().bg(ui::color(tone)))
            .child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).child(toast.title.clone()))
            .children(close);
        let card = div()
            .w_full()
            .flex()
            .flex_col()
            .pl(px(14.0))
            .pr(px(10.0))
            .py(px(11.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(border)
            .bg(popover)
            .text_sm()
            .text_color(foreground)
            .shadow_lg()
            // What is under a toast isn't clicked through it.
            .occlude()
            .child(head);
        let Kind::Problem { problem, open, copied, .. } = &toast.kind else { return card };
        let (summary, detail) = split_message(&problem.message);
        // Everything under the title lines up with it, past the dot.
        let under = || div().ml(px(16.0)).mr(px(4.0));
        let log = (*open && !detail.is_empty()).then(|| {
            under()
                .id(("toast-log", id))
                .mt_2()
                .max_h(px(180.0))
                .overflow_y_scroll()
                .px(px(10.0))
                .py_2()
                .rounded(px(6.0))
                .border_1()
                .border_color(border)
                .bg(gpui_kit::black().opacity(0.28))
                .font_family("Consolas")
                .text_size(px(11.0))
                .line_height(px(16.5))
                .text_color(muted)
                .child(SharedString::from(detail.clone()))
        });
        let details = (!detail.is_empty()).then(|| {
            Self::action(("toast-details", id), if *open { "Hide details" } else { "Details" }, cx).on_click(cx.listener(
                move |settings, _, _, cx| {
                    settings.toasts.toggle(id);
                    cx.notify();
                },
            ))
        });
        let copy = Self::action(("toast-copy", id), if *copied { "Copied" } else { "Copy" }, cx)
            .on_click(cx.listener(move |settings, _, _, cx| settings.copy(id, cx)));
        let foot = under()
            .mt_2()
            .flex()
            .items_center()
            .gap(px(14.0))
            .children(details)
            .child(div().flex_1())
            .child(div().font_family("Consolas").text_size(px(10.5)).text_color(muted.opacity(0.7)).child(problem.code))
            .child(copy);
        card.child(under().mt(px(2.0)).text_size(px(12.5)).text_color(foreground.opacity(0.78)).child(SharedString::from(summary)))
            .children(log)
            .child(foot)
    }

    /// The toasts, stacked in the window's bottom-right corner; nothing while there is none.
    pub(super) fn toasts(&self, window: f32, cx: &mut Context<Self>) -> Option<Div> {
        let toasts: Vec<Div> = self.toasts.shown().to_vec().iter().map(|toast| self.toast(toast, cx)).collect();
        (!toasts.is_empty())
            .then(|| div().absolute().right(px(MARGIN)).bottom(px(MARGIN)).w(px(width(window))).flex().flex_col().gap_2().children(toasts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(n: usize) -> Problem {
        Problem { title: format!("Couldn't save {n}"), message: "disk full (os error 112)".into(), code: "SETTINGS_SAVE" }
    }

    fn at() -> Timestamp {
        "2026-10-26T18:00:00Z".parse().unwrap()
    }

    fn titles(toasts: &Toasts) -> Vec<String> {
        toasts.shown().iter().map(|toast| toast.title.to_string()).collect()
    }

    #[test]
    fn a_problem_stays_until_it_is_closed() {
        let mut toasts = Toasts::default();
        let id = toasts.problem(problem(1), at());
        assert_eq!(titles(&toasts), ["Couldn't save 1"]);
        assert!(
            matches!(&toasts.shown()[0].kind, Kind::Problem { problem, open: false, copied: false, .. } if problem.code == "SETTINGS_SAVE")
        );
        toasts.close(id);
        assert!(toasts.shown().is_empty());
    }

    #[test]
    fn copies_the_code_the_title_the_words_and_when_it_happened() {
        assert_eq!(problem_text(&problem(1), at()), "[SETTINGS_SAVE] Couldn't save 1\ndisk full (os error 112)\n2026-10-26T18:00:00.000Z");
        let mut toasts = Toasts::default();
        let id = toasts.problem(problem(1), at());
        assert_eq!(toasts.set_copied(id, true), Some(problem_text(&problem(1), at())));
        assert!(matches!(toasts.shown()[0].kind, Kind::Problem { copied: true, .. }));
        // It reads Copy again a moment later.
        toasts.set_copied(id, false);
        assert!(matches!(toasts.shown()[0].kind, Kind::Problem { copied: false, .. }));
        // A note has nothing to copy, nor a toast that is gone.
        let note = toasts.note("Saved");
        assert_eq!([toasts.set_copied(note, true), toasts.set_copied(99, true)], [None, None]);
    }

    #[test]
    fn puts_a_tracebacks_first_line_up_front_and_folds_the_rest_away() {
        let message = "PersonaPlex stopped (exit code: 1):\n  File \"x.py\", line 1\nRuntimeError: boom\n";
        assert_eq!(
            split_message(message),
            ("PersonaPlex stopped (exit code: 1)".into(), "  File \"x.py\", line 1\nRuntimeError: boom".into())
        );
        let mut toasts = Toasts::default();
        let id = toasts.problem(Problem { title: "PersonaPlex didn't start".into(), message: message.into(), code: "PERSONA_TEST" }, at());
        toasts.toggle(id);
        assert!(matches!(toasts.shown()[0].kind, Kind::Problem { open: true, .. }));
        toasts.toggle(id);
        assert!(matches!(toasts.shown()[0].kind, Kind::Problem { open: false, .. }));
    }

    #[test]
    fn has_nothing_to_fold_when_the_words_fit_on_a_line() {
        assert_eq!(split_message("disk full"), ("disk full".into(), String::new()));
        assert_eq!(split_message("  \n"), (String::new(), String::new()));
        assert_eq!(split_message("first\n\n\nlast\n\n"), ("first".into(), "last".into()));
    }

    #[test]
    fn shows_the_same_problem_once_and_keeps_only_the_latest_few() {
        let mut toasts = Toasts::default();
        toasts.problem(problem(1), at());
        toasts.problem(problem(1), at());
        assert_eq!(toasts.shown().len(), 1);
        for n in 2..=MAX_TOASTS + 2 {
            toasts.problem(problem(n), at());
        }
        assert_eq!(toasts.shown().len(), MAX_TOASTS);
        assert_eq!(titles(&toasts)[0], "Couldn't save 3");
    }

    #[test]
    fn a_note_shown_again_is_another_toast_so_the_first_ones_timer_does_not_close_it() {
        let mut toasts = Toasts::default();
        let first = toasts.note("Saved");
        let again = toasts.note("Saved");
        assert_eq!((toasts.shown().len(), toasts.shown()[0].id), (1, again));
        // The first one's time is up: nothing of that id is left to close.
        toasts.close(first);
        assert_eq!(titles(&toasts), ["Saved"]);
        toasts.close(again);
        assert!(toasts.shown().is_empty());
    }

    #[test]
    fn the_stack_keeps_inside_a_narrow_window() {
        assert_eq!([width(820.0), width(400.0), width(20.0)], [380.0, 368.0, 0.0]);
    }
}
