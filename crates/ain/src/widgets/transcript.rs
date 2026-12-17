//! What the computer plays, written down as it is heard: the tab starts and stops listening and
//! lists the lines, to copy or clear; the pill follows the listening. It runs on dictation's speech
//! model or on an AI provider, chosen in Settings.

use std::mem::discriminant;

use ain_core::{
    features::transcript::{self as backend, Line, Phase},
    popup::Surface,
};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use jiff::{Timestamp, tz::TimeZone};

use crate::locale::Locale;

use super::{
    dictation::{ENGINE, REMOTE_MODEL, SHOW_PROBLEM_MS, STOP, chip, clock, head, main_button, now_ms, status},
    speech_settings::{Capability, Engine, Own, panel},
};
use crate::{
    app::Ain,
    options::{Field, Kind},
    panel::{PanelBody, PanelCx, button, plain, reachable},
    surfaces::overview::model,
    ui::Look,
    widget::{self, Command, Glance, Mark, Meta, Tone, Widget, mount},
};

/// Its own engine: dictation's speech model, on this computer.
const DICTATION_MODEL: Own = Own { label: "On this computer", detail: "Dictation's speech model; nothing leaves the computer" };

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    overview: Some("heard"),
    options: &[
        // Drawn by the settings panel, which knows the providers.
        ENGINE,
        REMOTE_MODEL,
        Field::new("times", "Show times", Kind::Toggle(true)),
    ],
    commands: &[Command {
        id: "toggle",
        label: "Transcribe the computer's sound",
        description: "Starts writing down what the computer plays; press again to stop.",
        shortcut: Some("Ctrl+Alt+KeyH"),
        surface: Surface::Action,
    }],
    settings_panel: Some(|window, cx| cx.new(|cx| Panel::new(window, cx)).into()),
    ..Meta::new(
        "transcript",
        "Transcript",
        "Writes down the computer's sound: videos, calls, chats.",
        r#"<path d="M4.25 6.5a3.75 3.75 0 1 1 7.5 0c0 1.9-1.5 2.6-2.1 3.6-.5.8-.4 2.15-1.65 2.9-1 .6-2.3.2-2.75-.75"/><path d="M6.25 6.5a1.75 1.75 0 0 1 3.5 0"/>"#,
        |cx| mount(cx, Transcript::new),
    )
};

/// The pill's tint while the computer is listened to.
const LISTENING: u32 = 0xff453a;
/// The tallest the list of lines gets in the tab, in px: past it, it scrolls.
const LINES: f32 = 180.0;
/// How close to its end (px) the list is still taken to follow the newest line.
const PINNED: f32 = 24.0;

/// A line's time of day in `zone` as `locale` writes it, e.g. 14:05:09.
fn time_in(at: u64, zone: TimeZone, locale: Locale) -> String {
    let at = Timestamp::from_millisecond(i64::try_from(at).unwrap_or(i64::MAX)).unwrap_or(Timestamp::UNIX_EPOCH);
    locale.time_with_seconds(&at.to_zoned(zone))
}

/// A line's time of day, on this computer's clock and as this system writes it.
pub fn time_of(at: u64) -> String {
    time_in(at, TimeZone::system(), Locale::system())
}

/// The transcript as text to paste: one line each, after its time when `times` is on.
pub fn as_text(lines: &[Line], times: bool) -> String {
    let written = |line: &Line| if times { format!("[{}] {}", time_of(line.at), line.text) } else { line.text.clone() };
    lines.iter().map(written).collect::<Vec<_>>().join("\n")
}

/// The pill while listening: a recording dot and the time, then problems for a moment. `since` is when the phase began.
pub fn transcript_glance(phase: &Phase, since: u64, now: u64) -> Option<Glance> {
    let fresh = now.saturating_sub(since) < SHOW_PROBLEM_MS;
    match phase {
        Phase::Listening { level, seconds } => {
            Some(Glance { mark: Some(Mark::Rec), level: Some(*level), wide: true, ..Glance::text(clock(*seconds)) })
        }
        Phase::Finishing => Some(Glance { mark: Some(Mark::Eq), wide: true, ..Glance::text("Finishing…") }),
        Phase::NeedsModel => fresh.then(|| Glance { tone: Some(Tone::Alert), wide: true, ..Glance::text("Get the model first") }),
        Phase::Error { .. } => fresh.then(|| Glance { tone: Some(Tone::Alert), ..Glance::text("Transcript failed") }),
        Phase::Idle => None,
    }
}

/// The line next to the main button; `heard` is how many lines the transcript has.
pub fn status_text(phase: &Phase, heard: usize) -> String {
    match phase {
        Phase::Idle if heard > 0 => format!("{heard} line{} heard.", if heard == 1 { "" } else { "s" }),
        Phase::Idle => "Press the transcript shortcut (Ctrl+Alt+H) to write down what the computer plays: a video, a call, a chat.".into(),
        Phase::NeedsModel => "Download a speech model in Dictation's settings, or pick an AI provider in this widget's settings.".into(),
        Phase::Listening { .. } => "Listening to the computer's sound…".into(),
        Phase::Finishing => "Writing down the last words…".into(),
        Phase::Error { message } => message.clone(),
    }
}

/// Whether a list scrolled `scrolled` px down, of the `most` it can be, follows its newest line:
/// it does unless the user scrolled up to read.
fn follows(scrolled: f32, most: f32) -> bool {
    most - scrolled < PINNED
}

pub struct Transcript {
    phase: Phase,
    /// When the phase began, in Unix milliseconds.
    since: u64,
    lines: Vec<Line>,
    list: ScrollHandle,
    /// The line of the overview's panel last copied, and until when it says so.
    copied: Option<(usize, u64)>,
}

impl Transcript {
    fn new(cx: &mut Context<Self>) -> Self {
        widget::follow::<backend::PhaseChanged, _>(cx, |view, event, cx| {
            view.take(event.0);
            cx.notify();
        });
        widget::follow::<backend::LinesChanged, _>(cx, |view, event, cx| {
            view.take_lines(event.0);
            cx.notify();
        });
        let transcript = &cx.global::<Ain>().services.transcript;
        let list = ScrollHandle::new();
        list.scroll_to_bottom();
        Self { phase: transcript.state(), since: 0, lines: transcript.lines(), list, copied: None }
    }

    fn take(&mut self, next: Phase) {
        if discriminant(&next) != discriminant(&self.phase) {
            self.since = now_ms();
        }
        self.phase = next;
    }

    fn take_lines(&mut self, next: Vec<Line>) {
        let (scrolled, most) = (-f32::from(self.list.offset().y), f32::from(self.list.max_offset().y));
        if follows(scrolled, most) {
            self.list.scroll_to_bottom();
        }
        self.lines = next;
    }

    fn control(command: backend::Command, cx: &App) {
        if let Err(e) = cx.global::<Ain>().services.transcript.control(command) {
            eprintln!("ain: transcript: {e}");
        }
    }

    /// Starts or stops listening; where the speech model is missing, goes to where it is set up.
    fn listen(&mut self, cx: &mut Context<Self>) {
        match self.phase {
            Phase::NeedsModel => crate::app::open_settings(cx, Some("widgets:transcript")),
            _ => Self::control(backend::Command::Toggle, cx),
        }
    }

    /// Copies a line of what was heard, and says so for a moment where its time was.
    fn copy(&mut self, at: usize, text: String, cx: &mut Context<Self>) {
        if cx.global::<Ain>().services.clipboard.copy(text).is_ok() {
            self.copied = Some((at, now_ms() + model::COPIED_FOR));
            cx.notify();
        }
    }
}

impl Widget for Transcript {
    fn glance(&self, now: u64, _: &App) -> Option<Glance> {
        transcript_glance(&self.phase, self.since, now)
    }

    fn ambient(&self) -> Option<u32> {
        matches!(self.phase, Phase::Listening { .. }).then_some(LISTENING)
    }

    /// What the computer just heard: the newest two lines, a click copies one, and a button starts
    /// or stops the listening.
    fn panel(&mut self, panel: &mut PanelCx, cx: &mut Context<Self>) -> Option<PanelBody> {
        let look = panel.look;
        let now = now_ms();
        let state = model::heard_state(&self.phase);
        let action = model::heard_button(&self.phase).map(|label| {
            let main = !matches!(self.phase, Phase::Listening { .. });
            button("heard-toggle", label, main && label == "Listen", panel.focus("heard-toggle", cx), look)
                .h(px(26.0))
                .px(px(10.0))
                .my(px(-3.0))
                .on_click(cx.listener(|view, _, _, cx| view.listen(cx)))
                .into_any_element()
        });
        let lines = model::latest_lines(&self.lines);
        if lines.is_empty() {
            let text = match &self.phase {
                Phase::Error { message } => message.clone(),
                Phase::NeedsModel => "Dictation's speech model isn't downloaded".into(),
                _ => "Nothing heard yet".into(),
            };
            return Some(PanelBody { height: model::EMPTY_BODY, state: Some(state.into()), action, content: plain(text, look) });
        }
        let rows: Vec<AnyElement> = lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let text = line.text.clone();
                let copied = self.copied.is_some_and(|(at, until)| at == index && until > now);
                let when = if copied { "Copied".to_string() } else { time_of(line.at) };
                let row = div()
                    .id(("heard", index))
                    .h(px(model::HEARD_ROW))
                    .px(px(6.0))
                    .mx(px(-6.0))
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
                    .aria_label(format!("Copy: {text}"))
                    .child(div().flex_1().min_w_0().truncate().child(SharedString::from(text.clone())))
                    .child(div().flex_none().text_size(px(11.0)).text_color(look.muted).child(SharedString::from(when)))
                    .on_click(cx.listener(move |view, _, _, cx| view.copy(index, text.clone(), cx)));
                reachable(row, panel.focus(&format!("heard:{index}"), cx)).into_any_element()
            })
            .collect();
        let count = rows.len();
        Some(PanelBody {
            height: model::stacked(count, model::HEARD_ROW, 0.0),
            state: Some(state.into()),
            action,
            content: div().flex().flex_col().mt(px(-4.0)).children(rows).into_any_element(),
        })
    }
}

impl Render for Transcript {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let times = cx.global::<Ain>().settings.flag(META.id, "times", true);
        let level = if let Phase::Listening { level, .. } = self.phase { Some(level) } else { None };
        let enabled = self.phase != Phase::Finishing;

        let mut main = main_button("transcribe", if level.is_some() { STOP } else { META.icon }, level.is_some(), enabled, &look);
        if enabled {
            main = main.on_click(cx.listener(|_, _, _, cx| Self::control(backend::Command::Toggle, cx)));
        }
        let copy = chip("copy", "Copy", false, &look).on_click(cx.listener(move |view, _, _, cx| {
            let (clipboard, text) = (cx.global::<Ain>().services.clipboard.clone(), as_text(&view.lines, times));
            // Another app may be holding the clipboard: it is waited for off the main thread.
            cx.background_spawn(async move {
                if let Err(e) = clipboard.copy(text) {
                    eprintln!("ain: transcript: couldn't copy the text: {e}");
                }
            })
            .detach();
        }));
        let clear = chip("clear", "Clear", false, &look).on_click(cx.listener(|_, _, _, cx| Self::control(backend::Command::Clear, cx)));
        let heard = !self.lines.is_empty();
        let head = head(main, status(status_text(&self.phase, self.lines.len()), false), level, None, &look)
            .children(heard.then_some(copy))
            .children(heard.then_some(clear));

        let muted = look.muted;
        let rows = self.lines.iter().map(|line| {
            let time = times.then(|| div().flex_none().text_color(muted).child(SharedString::from(time_of(line.at))));
            div()
                .flex()
                .flex_none()
                .gap(px(8.0))
                .children(time)
                .child(div().flex_1().min_w_0().child(SharedString::from(line.text.clone())))
        });
        let list = div()
            .id("lines")
            .max_h(px(LINES))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .text_size(px(12.5))
            .line_height(px(17.5))
            .overflow_y_scroll()
            .track_scroll(&self.list)
            .children(rows);
        div().flex().flex_col().gap(px(12.0)).child(head).children(heard.then_some(list))
    }
}

/// Transcript's part of its Settings page: what runs it.
struct Panel {
    engine: Entity<Engine>,
}

impl Panel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { engine: cx.new(|cx| Engine::new(META.id, Capability::Stt, DICTATION_MODEL, window, cx)) }
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        panel().child(self.engine.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 14:05:09 on 27 October 2026, UTC.
    const AT: u64 = 1_793_109_909_000;

    fn lines() -> Vec<Line> {
        vec![Line { at: AT, text: "Hello there.".into() }, Line { at: AT + 4000, text: "How are you?".into() }]
    }

    fn error(message: &str) -> Phase {
        Phase::Error { message: message.into() }
    }

    #[test]
    fn the_pill_shows_the_time_while_listening_then_problems_for_a_moment() {
        assert_eq!(
            transcript_glance(&Phase::Listening { level: 0.2, seconds: 65.0 }, 0, 99_000),
            Some(Glance { mark: Some(Mark::Rec), level: Some(0.2), wide: true, ..Glance::text("1:05") })
        );
        assert_eq!(transcript_glance(&Phase::Idle, 0, 0), None);
        assert_eq!(
            transcript_glance(&Phase::Finishing, 0, 0),
            Some(Glance { mark: Some(Mark::Eq), wide: true, ..Glance::text("Finishing…") })
        );
        assert_eq!(
            transcript_glance(&Phase::NeedsModel, 0, 1000),
            Some(Glance { tone: Some(Tone::Alert), wide: true, ..Glance::text("Get the model first") })
        );
        assert_eq!(transcript_glance(&Phase::NeedsModel, 0, 6000), None);
        assert_eq!(transcript_glance(&error("x"), 0, 1000), Some(Glance { tone: Some(Tone::Alert), ..Glance::text("Transcript failed") }));
        assert_eq!(transcript_glance(&error("x"), 0, 6000), None);
    }

    #[test]
    fn says_what_it_is_doing() {
        assert!(status_text(&Phase::Idle, 0).contains("Ctrl+Alt+H"));
        assert!(status_text(&Phase::NeedsModel, 0).contains("speech model"));
        assert!(status_text(&Phase::Listening { level: 0.0, seconds: 0.0 }, 0).contains("Listening"));
        assert!(status_text(&Phase::Finishing, 3).contains("last words"));
        assert_eq!(status_text(&error("No PipeWire"), 0), "No PipeWire");
    }

    #[test]
    fn counts_the_lines_heard() {
        assert_eq!(status_text(&Phase::Idle, 2), "2 lines heard.");
        assert_eq!(status_text(&Phase::Idle, 1), "1 line heard.");
    }

    #[test]
    fn writes_the_transcript_as_text_with_or_without_its_times() {
        let lines = lines();
        assert_eq!(as_text(&lines, false), "Hello there.\nHow are you?");
        assert_eq!(as_text(&lines, true), format!("[{}] Hello there.\n[{}] How are you?", time_of(AT), time_of(AT + 4000)));
        assert_eq!(as_text(&[], true), "");
    }

    #[test]
    fn writes_a_lines_time_of_day() {
        let french = Locale::of("fr-FR");
        assert_eq!(time_in(AT, TimeZone::UTC, french), "14:05:09");
        assert_eq!(time_in(AT + 4000, TimeZone::UTC, french), "14:05:13");
        assert_eq!(time_in(AT, TimeZone::UTC, Locale::of("en-US")), "02:05:09 PM");
        assert_eq!(time_in(u64::MAX, TimeZone::UTC, french).len(), 8, "a time that can't be is still a time");
    }

    #[test]
    fn follows_the_newest_line_unless_the_user_scrolled_up_to_read() {
        assert!(follows(0.0, 0.0), "a list that fits");
        assert!(follows(480.0, 500.0));
        assert!(!follows(100.0, 500.0));
    }

    #[test]
    fn tints_the_island_only_while_listening() {
        let view = |phase| Transcript { phase, since: 0, lines: Vec::new(), list: ScrollHandle::new(), copied: None };
        assert_eq!(view(Phase::Idle).ambient(), None);
        assert_eq!(view(Phase::Listening { level: 0.0, seconds: 0.0 }).ambient(), Some(0xff453a));
    }

    #[test]
    fn a_new_phase_starts_its_clock_and_a_new_level_does_not() {
        let mut view = Transcript { phase: Phase::Idle, since: 0, lines: Vec::new(), list: ScrollHandle::new(), copied: None };
        view.take(Phase::Listening { level: 0.4, seconds: 3.0 });
        let began = view.since;
        assert!(began > 0);
        view.since = 1;
        view.take(Phase::Listening { level: 0.5, seconds: 4.0 });
        assert_eq!(view.since, 1);
        view.take_lines(lines());
        assert_eq!(view.lines.len(), 2);
    }

    #[test]
    fn its_settings_leave_the_engine_to_the_panel_and_show_times_by_default() {
        let field = |key: &str| META.options.iter().find(|field| field.key == key).copied().unwrap();
        assert!(field("engine").in_panel && field("remoteModel").in_panel);
        assert_eq!((field("times").kind, field("times").in_panel), (Kind::Toggle(true), false));
        assert!(META.settings_panel.is_some());
        assert!(DICTATION_MODEL.detail.contains("Dictation's speech model"));
    }

    #[test]
    fn starts_and_stops_from_its_shortcut() {
        let [command] = META.commands else { panic!("one command") };
        assert_eq!(
            (command.id, command.label, command.shortcut, command.surface),
            ("toggle", "Transcribe the computer's sound", Some("Ctrl+Alt+KeyH"), Surface::Action)
        );
        assert_eq!((META.glance, META.tab), (true, true));
    }
}
