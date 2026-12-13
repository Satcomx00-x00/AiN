//! Easing and tweening: how the island moves from one size to another, and whether the system
//! wants it to move at all.

use std::time::{Duration, Instant};

use gpui_kit::{AnimationExt, ElementId, IntoElement, SpringAnimation, SpringAnimationElement, SpringConfig, Styled, px};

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

/// Decelerates into place.
pub const SETTLE: Bezier = Bezier(0.32, 0.72, 0.0, 1.0);
/// Overshoots a little, then settles: opening, and live activities.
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

/// A size on its way to another.
#[derive(Debug, Clone, Copy)]
pub struct Tween {
    from: Size,
    to: Size,
    started: Instant,
    duration: Duration,
    easing: Bezier,
}

impl Tween {
    /// Already there.
    pub fn at_rest(size: Size) -> Self {
        Self { from: size, to: size, started: Instant::now(), duration: Duration::ZERO, easing: SETTLE }
    }

    pub fn target(&self) -> Size {
        self.to
    }

    /// Heads for `to` from wherever it is now.
    pub fn go(&mut self, to: Size, duration: Duration, easing: Bezier, now: Instant) {
        *self = Self { from: self.now(now), to, started: now, duration, easing };
    }

    pub fn moving(&self, now: Instant) -> bool {
        now.duration_since(self.started) < self.duration
    }

    pub fn now(&self, now: Instant) -> Size {
        if !self.moving(now) {
            return self.to;
        }
        let progress = self.easing.at(now.duration_since(self.started).as_secs_f32() / self.duration.as_secs_f32());
        let mix = |from: f32, to: f32| from + (to - from) * progress;
        Size { width: mix(self.from.width, self.to.width), height: mix(self.from.height, self.to.height) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::size;

    #[test]
    fn curves_start_at_zero_and_end_at_one() {
        for curve in [SETTLE, SPRING, EASE_OUT] {
            assert!(curve.at(0.0).abs() < 1e-3 && (curve.at(1.0) - 1.0).abs() < 1e-3, "{curve:?}");
        }
        assert!(SETTLE.at(0.5) > 0.5, "decelerates");
        assert!((0.0..=1.0).contains(&SETTLE.at(0.3)));
        assert!((0..=100).any(|i| SPRING.at(i as f32 / 100.0) > 1.0), "overshoots");
    }

    #[test]
    fn a_tween_moves_then_rests_on_its_target() {
        let start = Instant::now();
        let mut tween = Tween::at_rest(size(200.0, 32.0));
        assert!(!tween.moving(start));
        tween.go(size(420.0, 188.0), Duration::from_millis(500), SETTLE, start);
        let mid = tween.now(start + Duration::from_millis(250));
        assert!(mid.width > 200.0 && mid.width < 420.0 && tween.moving(start + Duration::from_millis(250)));
        assert_eq!(tween.now(start + Duration::from_millis(500)), size(420.0, 188.0));
        // Redirected mid-way, it leaves from where it was.
        tween.go(size(200.0, 32.0), Duration::from_millis(500), SETTLE, start + Duration::from_millis(250));
        assert_eq!(tween.now(start + Duration::from_millis(250)), mid);
    }
}
