//! Easing and tweening: how the island moves from one size to another, and whether the system
//! wants it to move at all.

use std::time::Instant;

use gpui_kit::{AnimationExt, ElementId, IntoElement, SpringAnimation, SpringAnimationElement, SpringConfig, SpringState, Styled, px};

use crate::geometry::Size;

/// Whether the user asked the system for less motion (Windows' "Animation effects", GNOME's
/// "Animations"). Where the system doesn't say, or can't be asked, motion is fine.
pub fn prefers_reduced_motion() -> bool {
    os::reduced()
}

#[cfg(windows)]
mod os {
    use windows::{
        Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW},
        core::BOOL,
    };

    pub fn reduced() -> bool {
        let mut animated = BOOL(1);
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL, to the local it is given.
        let asked = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut animated).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
        };
        asked.is_ok() && !animated.as_bool()
    }
}

#[cfg(target_os = "linux")]
mod os {
    pub fn reduced() -> bool {
        // GNOME's switch, which the other desktops that follow its settings read too.
        let said = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "enable-animations"]).output();
        said.is_ok_and(|said| said.status.success() && String::from_utf8_lossy(&said.stdout).trim() == "false")
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    pub fn reduced() -> bool {
        false
    }
}

/// Things arriving: a little under critical damping (ζ ≈ 0.87), so they settle with a hint of life.
pub const ARRIVE: SpringConfig = SpringConfig::new(240.0, 27.0, 1.0);
/// Things going: stiff and critically damped, so they are quick and don't bounce on the way out.
pub const LEAVE: SpringConfig = SpringConfig::new(1400.0, 75.0, 1.0);
/// A panel changing height, the screen dimming for a dialog: critically damped, never overshooting.
pub const GLIDE: SpringConfig = SpringConfig::new(420.0, 41.0, 1.0);

/// A spring's value is 0–1 once settled but may leave that range on the way (it overshoots).
/// Opacity never does: only the movement overshoots.
pub fn clamped(value: f32) -> f32 {
    value.clamp(0.0, 1.0)
}

/// Fades `element` in with a spring toward `target` (0 or 1), after having it come from `from`
/// px to the side and below its place. The element's `id` is where the spring's state is kept.
/// The element ends up positioned relative to its place: give it a parent that is positioned.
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

/// A CSS-style `cubic-bezier(x1, y1, x2, y2)` timing function.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bezier(pub f32, pub f32, pub f32, pub f32);

/// Overshoots a little, then settles: a notification card arriving.
pub const SPRING: Bezier = Bezier(0.34, 1.3, 0.64, 1.0);
pub const EASE_OUT: Bezier = Bezier(0.22, 1.0, 0.36, 1.0);

impl Bezier {
    /// Progress (which may overshoot 0–1) at `time` in 0–1.
    pub fn at(self, time: f32) -> f32 {
        let Self(x1, y1, x2, y2) = self;
        // Exactly at rest at both ends, whatever the bisection below would round to.
        if time <= 0.0 {
            return 0.0;
        }
        if time >= 1.0 {
            return 1.0;
        }
        let curve = |a: f32, b: f32, t: f32| {
            let u = 1.0 - t;
            3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
        };
        // The curve's x is monotonic in its parameter: bisect for the parameter that gives `time`.
        let (mut low, mut high) = (0.0f32, 1.0f32);
        for _ in 0..24 {
            let mid = (low + high) / 2.0;
            if curve(x1, x2, mid) < time { low = mid } else { high = mid }
        }
        curve(y1, y2, (low + high) / 2.0)
    }
}

/// How a size moves: one spring for each side, so that the width and the height each have their
/// own pace and their own bounce. ζ is the damping ratio: below 1 a spring overshoots and comes
/// back, at 1 it just arrives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feel {
    pub width: SpringConfig,
    pub height: SpringConfig,
}

/// Opening: the width leads and the height follows a beat later, with a little bounce (ζ ≈ 0.8
/// and ≈ 0.74), like a drop that spreads and then fills.
pub const UNFOLD: Feel = Feel { width: SpringConfig::new(300.0, 27.7, 1.0), height: SpringConfig::new(220.0, 21.9, 1.0) };
/// Folding back: no bounce (ζ = 1), and quicker than opening, as leaving should be.
pub const FOLD: Feel = Feel { width: SpringConfig::new(380.0, 39.0, 1.0), height: SpringConfig::new(320.0, 35.8, 1.0) };
/// A live activity widening the pill: a livelier width (ζ ≈ 0.7), the height as when folding.
pub const WIDEN: Feel = Feel { width: SpringConfig::new(260.0, 22.6, 1.0), height: FOLD.height };

/// How close to its target, in px, a side must be, and how slowly it must move, to be at rest: a
/// quarter of a pixel is not seen, and stopping the frames there spares the redraws of the tail.
const REST: f32 = 0.25;

/// A size on its way to another. It moves as two springs, which carry their speed along when the
/// target changes: the pointer leaving while the island is still opening turns it back without
/// the jerk of a timed curve starting over from standstill.
#[derive(Debug, Clone, Copy)]
pub struct Glide {
    /// Where each side (width, height) was, and how fast it moved, at `since`.
    from: [SpringState; 2],
    to: Size,
    since: Instant,
    feel: Feel,
}

impl Glide {
    /// Already there.
    pub fn at_rest(size: Size) -> Self {
        let rest = |length: f32| SpringState { position: length, velocity: 0.0 };
        Self { from: [rest(size.width), rest(size.height)], to: size, since: Instant::now(), feel: FOLD }
    }

    pub fn target(&self) -> Size {
        self.to
    }

    /// Where each side is by `now`: the spring's analytic step, which doesn't depend on how often it is asked.
    fn state(&self, now: Instant) -> [SpringState; 2] {
        let elapsed = now.saturating_duration_since(self.since).as_secs_f32();
        [self.feel.width.step(self.from[0], self.to.width, elapsed), self.feel.height.step(self.from[1], self.to.height, elapsed)]
    }

    /// Heads for `to` from wherever it is now, at the speed it has now.
    pub fn go(&mut self, to: Size, feel: Feel, now: Instant) {
        *self = Self { from: self.state(now), to, since: now, feel };
    }

    /// Is at `to`, with no speed: for when nothing should move.
    pub fn jump(&mut self, to: Size, now: Instant) {
        let rest = |length: f32| SpringState { position: length, velocity: 0.0 };
        *self = Self { from: [rest(to.width), rest(to.height)], to, since: now, feel: self.feel };
    }

    pub fn moving(&self, now: Instant) -> bool {
        let [width, height] = self.state(now);
        !self.feel.width.is_settled(width, self.to.width, REST) || !self.feel.height.is_settled(height, self.to.height, REST)
    }

    /// The size by `now`. A spring that overshoots never goes below nothing; one that has settled is exactly its target.
    pub fn now(&self, now: Instant) -> Size {
        if !self.moving(now) {
            return self.to;
        }
        let [width, height] = self.state(now);
        Size { width: width.position.max(0.0), height: height.position.max(0.0) }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::geometry::size;

    #[test]
    fn curves_start_at_zero_and_end_at_one() {
        for curve in [SPRING, EASE_OUT] {
            assert!(curve.at(0.0).abs() < 1e-3 && (curve.at(1.0) - 1.0).abs() < 1e-3, "{curve:?}");
        }
        assert!(EASE_OUT.at(0.5) > 0.5, "decelerates");
        assert!((0.0..=1.0).contains(&EASE_OUT.at(0.3)));
        assert!((0..=100).any(|i| SPRING.at(i as f32 / 100.0) > 1.0), "overshoots");
    }

    const SMALL: Size = size(200.0, 32.0);
    const OPEN: Size = size(420.0, 188.0);

    /// Every 8 ms of `from..to` (ms after `start`), the size.
    fn path(glide: &Glide, start: Instant, from: u64, to: u64) -> Vec<Size> {
        (from..to).step_by(8).map(|ms| glide.now(start + Duration::from_millis(ms))).collect()
    }

    #[test]
    fn a_glide_starts_at_rest_and_ends_exactly_on_its_target() {
        let start = Instant::now();
        let mut glide = Glide::at_rest(SMALL);
        assert!(!glide.moving(start));
        glide.go(OPEN, UNFOLD, start);
        assert!(glide.moving(start + Duration::from_millis(100)));
        let mid = glide.now(start + Duration::from_millis(100));
        assert!(mid.width > SMALL.width && mid.height > SMALL.height);
        assert!(!glide.moving(start + Duration::from_millis(1500)));
        assert_eq!(glide.now(start + Duration::from_millis(1500)), OPEN);
    }

    #[test]
    fn opening_overshoots_a_little_and_folding_never_does() {
        let start = Instant::now();
        let mut glide = Glide::at_rest(SMALL);
        glide.go(OPEN, UNFOLD, start);
        let opening = path(&glide, start, 0, 1200);
        let (widest, tallest) = (opening.iter().map(|s| s.width).fold(0.0, f32::max), opening.iter().map(|s| s.height).fold(0.0, f32::max));
        assert!(widest > OPEN.width && widest < OPEN.width * 1.1, "{widest}");
        assert!(tallest > OPEN.height && tallest < OPEN.height * 1.1, "{tallest}");
        // The width arrives before the height.
        let wide_at = |ms| glide.now(start + Duration::from_millis(ms)).width;
        let tall_at = |ms| glide.now(start + Duration::from_millis(ms)).height;
        assert!((wide_at(120) - SMALL.width) / (OPEN.width - SMALL.width) > (tall_at(120) - SMALL.height) / (OPEN.height - SMALL.height));
        let mut folding = Glide::at_rest(OPEN);
        folding.go(SMALL, FOLD, start);
        let back = path(&folding, start, 0, 1200);
        assert!(back.iter().all(|s| s.width >= SMALL.width - 0.1 && s.height >= SMALL.height - 0.1));
        assert!(back.windows(2).all(|pair| pair[1].height <= pair[0].height + 0.01), "folds without coming back up");
    }

    #[test]
    fn opening_and_folding_are_over_in_a_blink() {
        let start = Instant::now();
        let mut glide = Glide::at_rest(SMALL);
        glide.go(OPEN, UNFOLD, start);
        assert!(!glide.moving(start + Duration::from_millis(750)), "opening");
        let mut folding = Glide::at_rest(OPEN);
        folding.go(SMALL, FOLD, start);
        assert!(!folding.moving(start + Duration::from_millis(550)), "folding");
    }

    #[test]
    fn turning_back_midway_carries_the_speed_on() {
        let start = Instant::now();
        let mut glide = Glide::at_rest(SMALL);
        glide.go(OPEN, UNFOLD, start);
        let turn = start + Duration::from_millis(90);
        let before = glide.now(turn);
        glide.go(SMALL, FOLD, turn);
        // The place is the same, and what follows continues the motion rather than starting from a stop:
        // still heading up for a moment, in proportion to the speed it had.
        assert_eq!(glide.now(turn), before);
        let after = glide.now(turn + Duration::from_millis(16));
        assert!(after.height > before.height, "{} then {}", before.height, after.height);
        let (early, later) = (glide.now(turn + Duration::from_millis(250)), glide.now(turn + Duration::from_millis(1200)));
        assert!(early.height < before.height && later == SMALL);
    }

    #[test]
    fn jumping_is_there_at_once_with_no_speed() {
        let start = Instant::now();
        let mut glide = Glide::at_rest(SMALL);
        glide.go(OPEN, UNFOLD, start);
        glide.jump(SMALL, start + Duration::from_millis(50));
        assert!(!glide.moving(start + Duration::from_millis(50)));
        assert_eq!(glide.now(start + Duration::from_millis(60)), SMALL);
    }
}
