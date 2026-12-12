//! How the overview moves. Everything is a spring rather than a timed curve: a thing interrupted
//! (a panel hidden while it was still arriving, a dialog closed while it was still opening) carries
//! its speed on to the new target instead of starting over, which is what makes it feel fluid.
//! GPUI keeps each spring's state under the element's id, and skips them all, drawing the end
//! state, when the system asks for less motion.

use std::time::Duration;

use gpui_kit::{AnimationExt, ElementId, IntoElement, SpringAnimation, SpringAnimationElement, SpringConfig, Styled, px};

/// Things arriving: a little under critical damping (ζ ≈ 0.87), so they settle with a hint of life.
pub const ARRIVE: SpringConfig = SpringConfig::new(240.0, 27.0, 1.0);
/// Things going: stiff and critically damped, so they are quick and don't bounce on the way out.
pub const LEAVE: SpringConfig = SpringConfig::new(1400.0, 75.0, 1.0);
/// A panel changing height, the screen dimming for a dialog: critically damped, never overshooting.
pub const GLIDE: SpringConfig = SpringConfig::new(420.0, 41.0, 1.0);

/// How long the window stays after it was asked to leave: its springs have settled by then.
pub const LEAVE_FOR: Duration = Duration::from_millis(180);
/// The time between one panel starting to arrive and the next.
pub const STAGGER: Duration = Duration::from_millis(38);
/// The most steps a staggered arrival takes: the veil, the bar, then a row of panels at a time.
pub const STAGES: usize = 6;

/// A spring's value is 0–1 once settled but may leave that range on the way (it overshoots).
/// Opacity never does: only the movement overshoots.
pub fn clamped(value: f32) -> f32 {
    value.clamp(0.0, 1.0)
}

/// Fades `element` in with a spring toward `target` (0 or 1), after having it come from `from`
/// px to the side and below its place. The element's `id` is where the spring's state is kept.
pub fn present<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    target: f32,
    config: SpringConfig,
    from: (f32, f32),
) -> SpringAnimationElement<E> {
    element.with_spring(id, SpringAnimation::new(config).to(target).from(0.0), move |element, value| {
        element.opacity(clamped(value)).relative().left(px((1.0 - value) * from.0)).top(px((1.0 - value) * from.1))
    })
}

/// Where an element's arrival stands: the spring's target, and the spring.
#[derive(Clone, Copy)]
pub struct Arrival {
    pub target: f32,
    pub config: SpringConfig,
}

impl Arrival {
    /// The arrival at `stage` of an element whose turn is `turn`, or its going when `closing`.
    pub fn at(stage: usize, turn: usize, closing: bool) -> Self {
        if closing { Self { target: 0.0, config: LEAVE } } else { Self { target: arrived(stage, turn), config: ARRIVE } }
    }
}

/// How far a panel has got by `stage` of the arrival: its target, 1 once it is its turn.
pub fn arrived(stage: usize, turn: usize) -> f32 {
    if stage >= turn { 1.0 } else { 0.0 }
}

/// The stage each element waits for: the veil is first, the bar follows, then the panels in the
/// order they go down their columns, one side then the other.
pub fn turn_of_panel(index: usize) -> usize {
    2 + index
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The damping ratio ζ = c / 2√(km).
    fn ratio(config: SpringConfig) -> f32 {
        config.damping / (2.0 * (config.stiffness * config.mass).sqrt())
    }

    #[test]
    fn arrivals_have_a_little_life_and_the_rest_never_bounce() {
        assert!((0.8..0.95).contains(&ratio(ARRIVE)), "{}", ratio(ARRIVE));
        for calm in [LEAVE, GLIDE] {
            assert!((ratio(calm) - 1.0).abs() < 0.02, "{}", ratio(calm));
        }
    }

    #[test]
    fn leaving_has_settled_by_the_time_the_window_goes() {
        let state = gpui_kit::SpringState { position: 1.0, velocity: 0.0 };
        let left = LEAVE.step(state, 0.0, LEAVE_FOR.as_secs_f32());
        assert!(left.position.abs() < 0.02, "still {} of the way", left.position);
        // Arriving settles to its target too, with an overshoot that stays small.
        let mut arriving = gpui_kit::SpringState { position: 0.0, velocity: 0.0 };
        let mut highest = 0.0f32;
        for _ in 0..120 {
            arriving = ARRIVE.step(arriving, 1.0, 1.0 / 120.0);
            highest = highest.max(arriving.position);
        }
        assert!((arriving.position - 1.0).abs() < 0.005 && (1.0..1.1).contains(&highest), "{highest}");
    }

    #[test]
    fn a_spring_value_that_overshoots_never_brightens() {
        assert_eq!((clamped(-0.1), clamped(0.4), clamped(1.07)), (0.0, 0.4, 1.0));
    }

    #[test]
    fn panels_arrive_one_after_the_other_after_the_veil_and_the_bar() {
        assert_eq!((arrived(0, 2), arrived(2, 2), arrived(5, 2), arrived(5, 6)), (0.0, 1.0, 1.0, 0.0));
        assert!(turn_of_panel(0) > 1 && turn_of_panel(3) <= STAGES);
    }
}
