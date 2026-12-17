//! A countdown: a ring that fills as time runs out, start/pause, reset, presets and "+1m".

use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Global, InteractiveElement, IntoElement, ParentElement, Render, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::{
    app::Ain,
    draw,
    options::{Field, Kind},
    panel::{PanelBody, PanelCx, Wish, button, reachable, wish},
    surfaces::overview::model,
    ui::{self, Look, mix},
    widget::{Glance, Meta, Tick, Tone, Widget, mount},
};

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    overview: Some("timer"),
    options: &[
        Field::new(
            "minutes",
            "Starting duration",
            Kind::Number { default: 5.0, min: 1.0, max: 180.0, step: 1.0, unit: "min", boxed: false },
        ),
        Field::new(crate::focus::QUIET, "Quiet notifications while it runs", Kind::Toggle(true))
            .hint("Do not disturb is on from the start of a countdown until it ends, then it goes back to what it was."),
        Field::new(crate::focus::PAUSE, "Pause the music when it starts", Kind::Toggle(true))
            .hint("A player that is playing is paused; it isn't started again at the end."),
    ],
    ..Meta::new(
        "timer",
        "Timer",
        "A countdown.",
        r#"<circle cx="8" cy="9" r="5.25"/><path d="M8 9V6.5M6.5 1.75h3M12.25 4.25l1-1"/>"#,
        |cx| {
            mount(cx, |cx| {
                let clock = clock(cx);
                // Whoever else drives the countdown (the overview) moves this tab too.
                cx.observe(&clock, |_, _, cx| cx.notify()).detach();
                Timer { clock }
            })
        },
    )
};

/// One minute, in milliseconds like every duration here.
const MIN: u64 = 60_000;
/// The longest countdown: a day.
const MAX: u64 = 24 * 60 * MIN;
/// Durations offered as chips, in minutes.
const PRESETS: [u64; 4] = [1, 5, 10, 25];
/// The ring's width and height.
const RING: f32 = 84.0;

const PLAY: &str =
    r#"<path d="M5.25 3.4v9.2a.6.6 0 0 0 .9.5l7.3-4.6a.6.6 0 0 0 0-1L6.15 2.9a.6.6 0 0 0-.9.5z" fill="currentColor" stroke="none"/>"#;
const PAUSE: &str = r#"<path d="M5.5 3.5v9M10.5 3.5v9" stroke-width="2.25"/>"#;
const RESET: &str = r#"<path d="M3.25 8a4.75 4.75 0 1 0 1.4-3.36M3.25 2.75v2.5h2.5"/>"#;
const CHECK: &str = r#"<path d="M3.5 8.5l3 3 6-7" stroke-width="2"/>"#;

/// Where the countdown stands. Durations are in milliseconds, instants in Unix milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Ready to count `duration` down.
    Idle {
        duration: u64,
    },
    Running {
        duration: u64,
        ends_at: u64,
    },
    Paused {
        duration: u64,
        left: u64,
    },
    /// Time is up, until dismissed.
    Done {
        duration: u64,
    },
}

impl State {
    /// The whole countdown, as the ring's caption shows it.
    pub fn duration(self) -> u64 {
        match self {
            Self::Idle { duration } | Self::Running { duration, .. } | Self::Paused { duration, .. } | Self::Done { duration } => duration,
        }
    }
}

/// Time left to count.
pub fn remaining(state: State, now: u64) -> u64 {
    match state {
        State::Running { ends_at, .. } => ends_at.saturating_sub(now),
        State::Paused { left, .. } => left,
        State::Idle { duration } => duration,
        State::Done { .. } => 0,
    }
}

/// How much of the countdown has gone by, 0–1.
pub fn progress(state: State, now: u64) -> f32 {
    match state {
        State::Done { .. } => 1.0,
        _ if state.duration() == 0 => 0.0,
        _ => 1.0 - remaining(state, now) as f32 / state.duration() as f32,
    }
}

/// A running countdown that reached its end is done.
pub fn settle(state: State, now: u64) -> State {
    match state {
        State::Running { duration, ends_at } if ends_at <= now => State::Done { duration },
        _ => state,
    }
}

/// What the main button does: start, pause, resume, or dismiss a finished countdown.
pub fn toggle(state: State, now: u64) -> State {
    match state {
        State::Idle { duration } if duration > 0 => State::Running { duration, ends_at: now + duration },
        State::Idle { .. } => state,
        State::Paused { duration, left } => State::Running { duration, ends_at: now + left },
        State::Running { duration, .. } => State::Paused { duration, left: remaining(state, now) },
        State::Done { duration } => State::Idle { duration },
    }
}

/// Adds `ms` to the countdown, whatever it is doing; never more than a day is left to count.
pub fn add(state: State, ms: u64, now: u64) -> State {
    match state {
        State::Idle { duration } => State::Idle { duration: (duration + ms).min(MAX) },
        State::Running { duration, ends_at } => State::Running { duration: duration + ms, ends_at: (ends_at + ms).min(now + MAX) },
        State::Paused { duration, left } => State::Paused { duration: duration + ms, left: (left + ms).min(MAX) },
        State::Done { .. } => State::Idle { duration: ms },
    }
}

/// A duration as "m:ss" or "h:mm:ss", a started second counting as a whole one.
pub fn fmt(ms: u64) -> String {
    let total = ms.div_ceil(1000);
    let (hours, minutes, seconds) = (total / 3600, (total % 3600) / 60, total % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// What the pill says: nothing while idle, the time left with a ring otherwise.
pub fn glance_of(state: State, now: u64) -> Option<Glance> {
    match state {
        State::Idle { .. } => None,
        State::Done { .. } => Some(Glance { progress: Some(1.0), tone: Some(Tone::Alert), ..Glance::text("Done") }),
        State::Paused { left, .. } => {
            Some(Glance { progress: Some(progress(state, now)), tone: Some(Tone::Muted), ..Glance::text(fmt(left)) })
        }
        State::Running { .. } => Some(Glance { progress: Some(progress(state, now)), ..Glance::text(fmt(remaining(state, now))) }),
    }
}

/// The big text inside the ring.
pub fn time_text(state: State, now: u64) -> String {
    if matches!(state, State::Done { .. }) { "Done".into() } else { fmt(remaining(state, now)) }
}

/// The caption under it.
pub fn sub_text(state: State) -> String {
    match state {
        State::Idle { .. } => "ready".into(),
        State::Done { duration } => format!("{} up", fmt(duration)),
        _ => format!("of {}", fmt(state.duration())),
    }
}

/// The main button's icon: what a click would do.
fn main_icon(state: State) -> &'static str {
    match state {
        State::Idle { .. } | State::Paused { .. } => PLAY,
        State::Running { .. } => PAUSE,
        State::Done { .. } => CHECK,
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// The countdown, as one thing the whole app shares: the timer's tab, its glance on the pill and
/// the overview all show and drive this one.
pub struct Clock {
    state: State,
}

impl Clock {
    pub fn state(&self) -> State {
        self.state
    }

    /// Takes `next` as the state; whoever follows the clock hears of it only if it changed.
    pub fn set(&mut self, next: State, cx: &mut Context<Self>) {
        if self.state != next {
            self.state = next;
            cx.notify();
        }
    }

    /// Settles a countdown that reached its end.
    pub fn settle(&mut self, now: u64, cx: &mut Context<Self>) {
        self.set(settle(self.state, now), cx);
    }
}

struct Shared(Entity<Clock>);

impl Global for Shared {}

/// The duration the option gives a countdown to begin with, in milliseconds.
pub fn starting(cx: &App) -> u64 {
    let minutes = cx.global::<Ain>().settings.number(META.id, "minutes", 5.0);
    (if minutes.is_finite() { minutes.clamp(1.0, 180.0).round() as u64 } else { 5 }) * MIN
}

/// The app's countdown, made the first time it is asked for, ready to count the duration the
/// widget's option gives.
pub fn clock(cx: &mut App) -> Entity<Clock> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let duration = starting(cx);
    let clock = cx.new(|_| Clock { state: State::Idle { duration } });
    cx.set_global(Shared(clock.clone()));
    crate::focus::follow(cx, &clock);
    clock
}

pub struct Timer {
    clock: Entity<Clock>,
}

impl Timer {
    fn set(&mut self, next: State, cx: &mut Context<Self>) {
        self.clock.update(cx, |clock, cx| clock.set(next, cx));
    }

    fn state(&self, cx: &App) -> State {
        self.clock.read(cx).state
    }
}

impl Widget for Timer {
    fn glance(&self, now: u64, cx: &App) -> Option<Glance> {
        // Settled here too: the pill may ask between two beats.
        glance_of(settle(self.state(cx), now), now)
    }

    fn tick(&mut self, tick: Tick, cx: &mut Context<Self>) {
        self.clock.update(cx, |clock, cx| clock.settle(tick.now, cx));
        crate::focus::reconcile(cx);
        if tick.visible {
            cx.notify();
        }
    }

    /// The countdown as a focus session: a ring with the time in it, the buttons beside it, and the
    /// two things a session does while it runs.
    fn panel(&mut self, panel: &mut PanelCx, cx: &mut Context<Self>) -> Option<PanelBody> {
        let look = panel.look;
        let now = now_ms();
        let state = settle(self.state(cx), now);
        let (fill_color, main) = match state {
            State::Running { .. } => (look.accent, "Pause"),
            State::Paused { .. } => (look.muted, "Resume"),
            State::Done { .. } => (look.done, "Dismiss"),
            State::Idle { .. } => (look.accent, "Start"),
        };
        let time = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(16.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(SharedString::from(time_text(state, now)));
        // The ring is also the way to a countdown of any length: a click asks for one.
        let ring = div()
            .id("focus-ring")
            .relative()
            .size(px(model::FOCUS_RING))
            .flex_none()
            .rounded_full()
            .border_2()
            .border_color(gpui_kit::transparent_black())
            .focus_visible({
                let ring = look.fg;
                move |style| style.border_color(ring)
            })
            .cursor_pointer()
            .role(Role::Button)
            .aria_label("Set a new countdown")
            .aria_keyshortcuts("N")
            .child(div().absolute().inset(px(-2.0)).child(draw::ring(progress(state, now), model::FOCUS_RING, 5.0, look.track, fill_color)))
            .child(time)
            .on_click(cx.listener(|_, _, _, cx| wish(cx, Wish::Timer)));
        let ring = reachable(ring, panel.focus("focus-ring", cx));
        let main = button("focus-main", main, !matches!(state, State::Running { .. }), panel.focus("focus-main", cx), look)
            .w_full()
            .on_click(cx.listener(|timer, _, _, cx| {
                let now = now_ms();
                timer.set(toggle(settle(timer.state(cx), now), now), cx);
            }));
        let more =
            button("focus-add", "+5 min", false, panel.focus("focus-add", cx), look).flex_1().on_click(cx.listener(|timer, _, _, cx| {
                let now = now_ms();
                timer.set(add(settle(timer.state(cx), now), 5 * MIN, now), cx);
            }));
        // Back to the duration a countdown begins with, whatever was added or asked for since.
        let reset = button("focus-reset", "Reset", false, panel.focus("focus-reset", cx), look).flex_1().on_click(cx.listener(
            |timer, _, _, cx| {
                let duration = starting(cx);
                timer.set(State::Idle { duration }, cx);
            },
        ));
        let buttons =
            div().flex_1().min_w_0().flex().flex_col().gap(px(8.0)).child(main).child(div().flex().gap(px(8.0)).child(more).child(reset));
        let top = div().h(px(model::FOCUS_RING)).flex().items_center().gap(px(14.0)).child(ring).child(buttons);
        let (quiet, pause) = {
            let settings = &cx.global::<Ain>().settings;
            (settings.flag(META.id, crate::focus::QUIET, true), settings.flag(META.id, crate::focus::PAUSE, true))
        };
        let switches = div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(switch("focus-quiet", "Quiet notifications", crate::focus::QUIET, quiet, panel, cx))
            .child(switch("focus-pause", "Pause the music", crate::focus::PAUSE, pause, panel, cx));
        let body = div().flex().flex_col().gap(px(12.0)).child(top).child(switches);
        Some(PanelBody {
            height: model::FOCUS_BODY,
            state: Some(model::focus_line(state).into()),
            action: None,
            content: body.into_any_element(),
        })
    }
}

/// A row with a switch at its end, bound to one of the timer's options.
fn switch(
    id: &'static str,
    label: &'static str,
    option: &'static str,
    on: bool,
    panel: &mut PanelCx,
    cx: &mut Context<Timer>,
) -> AnyElement {
    let look = panel.look;
    let knob = div().absolute().top(px(2.0)).left(px(if on { 16.0 } else { 2.0 })).size(px(16.0)).rounded_full().bg(gpui_kit::white());
    let track =
        div().relative().w(px(34.0)).h(px(20.0)).flex_none().rounded(px(10.0)).bg(if on { look.accent } else { look.hover }).child(knob);
    let row = div()
        .id(id)
        .h(px(model::SWITCH_ROW))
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
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(if on { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
        .child(div().flex_1().min_w_0().truncate().child(label))
        .child(track)
        .on_click(cx.listener(move |_, _, _, cx| {
            crate::app::save(cx, |settings| settings.set_option(META.id, option, serde_json::Value::Bool(!on)));
            // The session takes it up, or lets go, now rather than at the next beat.
            crate::focus::reconcile(cx);
        }));
    reachable(row, panel.focus(id, cx)).into_any_element()
}

/// A pill-shaped choice under the main buttons; `pressed` marks the one in effect.
fn chip(id: (&'static str, u64), label: String, pressed: bool, look: &Look) -> gpui_kit::Stateful<gpui_kit::Div> {
    let (hover, fg) = (look.hover, look.fg);
    let chip =
        ui::button(id, look).h(px(28.0)).px(px(12.0)).py(px(0.0)).rounded_full().text_size(px(12.0)).child(SharedString::from(label));
    if pressed {
        chip.bg(look.accent_soft).text_color(mix(look.palette.fg, look.palette.accent, 0.35)).hover(|chip| chip)
    } else {
        chip.bg(look.faint).text_color(look.muted).hover(move |chip| chip.bg(hover).text_color(fg))
    }
}

impl Render for Timer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let now = now_ms();
        let state = settle(self.state(cx), now);
        let idle = matches!(state, State::Idle { .. });

        let fill = match state {
            State::Paused { .. } => look.muted,
            State::Done { .. } => look.done,
            _ => look.accent,
        };
        let ring = div().relative().size(px(RING)).flex_none().child(draw::ring(progress(state, now), RING, 5.0, look.track, fill)).child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(19.0))
                        .line_height(px(22.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(look.fg)
                        .child(SharedString::from(time_text(state, now))),
                )
                .child(div().text_size(px(10.5)).line_height(px(13.0)).text_color(look.muted).child(SharedString::from(sub_text(state)))),
        );

        // The main button is the accent color when a click starts the countdown, quiet while it
        // runs, and the "done" color when time is up.
        let main = ui::round_button("main", 44.0, &look);
        let main = match state {
            State::Running { .. } => main.bg(look.hover).child(ui::icon(main_icon(state)).size(px(16.0)).text_color(look.fg)),
            State::Done { .. } => {
                main.bg(look.done).hover(|main| main).child(ui::icon(main_icon(state)).size(px(16.0)).text_color(look.on_accent))
            }
            _ => {
                let lit = mix(0xffffff, look.palette.accent, 0.2);
                main.bg(look.accent)
                    .hover(move |main| main.bg(lit))
                    .child(ui::icon(main_icon(state)).size(px(16.0)).text_color(look.on_accent))
            }
        }
        .on_click(cx.listener(|timer, _, _, cx| timer.set(toggle(settle(timer.state(cx), now_ms()), now_ms()), cx)));

        // Reset has nothing to do while the countdown is ready: it is dimmed and takes no click.
        let reset = ui::round_button("reset", 36.0, &look).child(ui::icon(RESET).size(px(16.0)).text_color(look.fg));
        let reset = if idle {
            reset.opacity(0.35).cursor_default().hover(|reset| reset)
        } else {
            reset.on_click(cx.listener(|timer, _, _, cx| timer.set(State::Idle { duration: timer.state(cx).duration() }, cx)))
        };

        let presets = PRESETS.into_iter().map(|minutes| {
            chip(("preset", minutes), format!("{minutes}m"), state == State::Idle { duration: minutes * MIN }, &look)
                .on_click(cx.listener(move |timer, _, _, cx| timer.set(State::Idle { duration: minutes * MIN }, cx)))
        });
        let plus = chip(("plus", 1), "+1m".into(), false, &look)
            .on_click(cx.listener(|timer, _, _, cx| timer.set(add(timer.state(cx), MIN, now_ms()), cx)));

        div().flex().items_center().gap(px(16.0)).child(ring).child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(div().flex().items_center().gap(px(6.0)).child(main).child(reset))
                .child(div().flex().flex_wrap().items_center().gap(px(6.0)).children(presets).child(plus)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_000_000;

    #[test]
    fn has_nothing_left_once_done_and_no_progress_without_a_duration() {
        assert_eq!(remaining(State::Done { duration: MIN }, 0), 0);
        assert_eq!(progress(State::Idle { duration: 0 }, 0), 0.0);
        assert_eq!(progress(State::Done { duration: MIN }, 0), 1.0);
        assert_eq!(progress(State::Running { duration: 4 * MIN, ends_at: NOW + 3 * MIN }, NOW), 0.25);
    }

    #[test]
    fn goes_back_to_its_duration_when_a_finished_timer_is_dismissed() {
        assert_eq!(toggle(State::Done { duration: MIN }, 0), State::Idle { duration: MIN });
    }

    #[test]
    fn does_not_start_without_a_duration() {
        assert_eq!(toggle(State::Idle { duration: 0 }, NOW), State::Idle { duration: 0 });
    }

    #[test]
    fn adds_time_before_starting_and_while_paused_up_to_a_day() {
        assert_eq!(add(State::Idle { duration: 5 * MIN }, MIN, 0), State::Idle { duration: 6 * MIN });
        assert_eq!(add(State::Idle { duration: MAX }, MIN, 0), State::Idle { duration: MAX });
        assert_eq!(add(State::Paused { duration: 5 * MIN, left: 2 * MIN }, MIN, 0), State::Paused { duration: 6 * MIN, left: 3 * MIN });
        assert_eq!(
            add(State::Running { duration: 5 * MIN, ends_at: NOW + 2 * MIN }, MIN, NOW),
            State::Running { duration: 6 * MIN, ends_at: NOW + 3 * MIN }
        );
        assert_eq!(
            add(State::Running { duration: MAX, ends_at: NOW + MAX }, MIN, NOW),
            State::Running { duration: MAX + MIN, ends_at: NOW + MAX }
        );
        assert_eq!(add(State::Done { duration: 5 * MIN }, MIN, 0), State::Idle { duration: MIN });
    }

    #[test]
    fn formats_a_duration_rounding_a_started_second_up() {
        assert_eq!(fmt(0), "0:00");
        assert_eq!(fmt(5 * MIN), "5:00");
        assert_eq!(fmt(59_001), "1:00");
        assert_eq!(fmt(61 * MIN + 5_000), "1:01:05");
    }

    #[test]
    fn starts_ready_and_says_nothing_on_the_pill() {
        let state = State::Idle { duration: 5 * MIN };
        assert_eq!((time_text(state, NOW).as_str(), sub_text(state).as_str(), main_icon(state)), ("5:00", "ready", PLAY));
        assert_eq!(glance_of(state, NOW), None);
    }

    #[test]
    fn picks_a_preset_adds_a_minute_and_counts_down_once_started() {
        let state = add(State::Idle { duration: 10 * MIN }, MIN, NOW);
        assert_eq!(time_text(state, NOW), "11:00");
        assert_ne!(state, State::Idle { duration: 10 * MIN });
        let running = toggle(state, NOW);
        assert_eq!((main_icon(running), sub_text(running).as_str()), (PAUSE, "of 11:00"));
        let later = NOW + MIN;
        assert_eq!(time_text(settle(running, later), later), "10:00");
        assert_eq!(glance_of(running, later).map(|glance| (glance.text.to_string(), glance.tone)), Some(("10:00".into(), None)));
        let paused = toggle(running, later);
        assert_eq!(paused, State::Paused { duration: 11 * MIN, left: 10 * MIN });
        assert_eq!((main_icon(paused), glance_of(paused, later).and_then(|glance| glance.tone)), (PLAY, Some(Tone::Muted)));
        // Resuming counts what was left from now on.
        assert_eq!(toggle(paused, later + 5 * MIN), State::Running { duration: 11 * MIN, ends_at: later + 15 * MIN });
    }

    #[test]
    fn says_when_time_is_up() {
        let running = toggle(State::Idle { duration: MIN }, NOW);
        assert_eq!(settle(running, NOW + MIN - 1), running);
        let done = settle(running, NOW + MIN);
        assert_eq!(done, State::Done { duration: MIN });
        assert_eq!((time_text(done, NOW + MIN).as_str(), sub_text(done).as_str(), main_icon(done)), ("Done", "1:00 up", CHECK));
        let glance = glance_of(done, NOW + MIN);
        assert_eq!(
            glance.map(|glance| (glance.text.to_string(), glance.progress, glance.tone)),
            Some(("Done".into(), Some(1.0), Some(Tone::Alert)))
        );
    }
}
