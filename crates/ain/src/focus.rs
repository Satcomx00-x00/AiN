//! A focus session: while the countdown runs, notifications keep quiet and the music can be paused,
//! as the timer's two options say. The countdown is the app's one, so this holds with the overview
//! closed, and it ends the moment the countdown does.

use ain_core::features::media::Control;
use gpui_kit::{App, Entity, Global};

use crate::{
    app::Ain,
    widgets::timer::{self, Clock, State},
};

/// The timer's option that quiets the notifications during a focus.
pub const QUIET: &str = "focus_quiet";
/// The timer's option that pauses the music when a focus starts.
pub const PAUSE: &str = "focus_pause";

/// Whether a focus is on: the countdown runs or is paused, not yet over.
pub fn under_way(state: State) -> bool {
    matches!(state, State::Running { .. } | State::Paused { .. })
}

/// What a change of the countdown means for the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// A countdown that wasn't on begins to run.
    Begins,
    Ends,
    Same,
}

pub fn turn(before: State, after: State) -> Turn {
    match (under_way(before), under_way(after)) {
        (false, true) if matches!(after, State::Running { .. }) => Turn::Begins,
        (true, false) => Turn::Ends,
        _ => Turn::Same,
    }
}

/// What to do about do not disturb: take it up, let it go, or nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quiet {
    Take,
    Release,
    Leave,
}

/// `wanted`: a focus is on and the user asked for quiet. `quiet`: do not disturb is on now.
/// `held`: it is on because this session turned it on. A quiet the user turned on is never let go.
pub fn quiet_step(wanted: bool, quiet: bool, held: bool) -> Quiet {
    match (wanted, quiet, held) {
        (true, false, _) => Quiet::Take,
        (false, true, true) => Quiet::Release,
        _ => Quiet::Leave,
    }
}

#[derive(Default)]
struct Session {
    /// The countdown as of the last change.
    last: Option<State>,
    /// Do not disturb is on because of the focus.
    held: bool,
}

impl Global for Session {}

/// Makes the focus follow the countdown, from now on.
pub fn follow(cx: &mut App, clock: &Entity<Clock>) {
    cx.set_global(Session { last: Some(clock.read(cx).state()), held: false });
    cx.set_global(ClockHandle(clock.clone()));
    cx.observe(clock, |clock, cx| {
        let after = clock.read(cx).state();
        let before = cx.global_mut::<Session>().last.replace(after);
        if before.is_some_and(|before| turn(before, after) == Turn::Begins) && cx.global::<Ain>().settings.flag("timer", PAUSE, true) {
            pause_music(cx);
        }
        reconcile(cx);
    })
    .detach();
}

/// Puts do not disturb as the session wants it. Called after every change of the countdown or of
/// the options, and on the timer's beat: saving settings makes the center read them again, which
/// would otherwise undo what the session set.
pub fn reconcile(cx: &mut App) {
    let Some(clock) = cx.try_global::<ClockHandle>().map(|handle| handle.0.clone()) else { return };
    let wanted = under_way(timer::settle(clock.read(cx).state(), now_ms())) && cx.global::<Ain>().settings.flag("timer", QUIET, true);
    let center = std::sync::Arc::clone(&cx.global::<Ain>().services.notifications);
    let mut settings = center.settings();
    let held = cx.global::<Session>().held;
    match quiet_step(wanted, settings.quiet, held) {
        Quiet::Take => {
            settings.quiet = true;
            center.configure(settings);
            cx.global_mut::<Session>().held = true;
        }
        Quiet::Release => {
            settings.quiet = false;
            center.configure(settings);
            cx.global_mut::<Session>().held = false;
        }
        // Over, and the quiet was already the user's: nothing is held any more.
        Quiet::Leave => {
            if !wanted {
                cx.global_mut::<Session>().held = false;
            }
        }
    }
}

struct ClockHandle(Entity<Clock>);

impl Global for ClockHandle {}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// Pauses the player if it is playing: it isn't started again when the session ends.
fn pause_music(cx: &mut App) {
    let media = &cx.global::<Ain>().services.media;
    if media.state().is_some_and(|track| track.playing) {
        let _ = media.control(Control::Toggle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNNING: State = State::Running { duration: 60_000, ends_at: 60_000 };
    const PAUSED: State = State::Paused { duration: 60_000, left: 30_000 };
    const IDLE: State = State::Idle { duration: 60_000 };
    const DONE: State = State::Done { duration: 60_000 };

    #[test]
    fn a_session_begins_when_the_countdown_runs_and_ends_when_it_stops() {
        assert_eq!(turn(IDLE, RUNNING), Turn::Begins);
        assert_eq!(turn(DONE, RUNNING), Turn::Begins);
        assert_eq!(turn(RUNNING, PAUSED), Turn::Same);
        assert_eq!(turn(PAUSED, RUNNING), Turn::Same);
        assert_eq!(turn(RUNNING, DONE), Turn::Ends);
        assert_eq!(turn(PAUSED, IDLE), Turn::Ends);
        assert_eq!(turn(IDLE, IDLE), Turn::Same);
        assert_eq!(turn(IDLE, PAUSED), Turn::Same);
    }

    #[test]
    fn takes_do_not_disturb_for_the_session_and_gives_back_only_its_own() {
        assert_eq!(quiet_step(true, false, false), Quiet::Take);
        assert_eq!(quiet_step(true, true, true), Quiet::Leave);
        assert_eq!(quiet_step(false, true, true), Quiet::Release);
        // The user's own quiet stays after the session.
        assert_eq!(quiet_step(false, true, false), Quiet::Leave);
        assert_eq!(quiet_step(true, true, false), Quiet::Leave);
        assert_eq!(quiet_step(false, false, false), Quiet::Leave);
    }
}
