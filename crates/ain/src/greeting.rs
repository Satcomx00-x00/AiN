//! Startup animations: what the pill plays when the island starts, and when one is picked or
//! played in Settings. Each is a function of time: given how long it has run, it says how the
//! pill looks (`Pose`), so the island only has to draw that.

use std::time::Duration;

use crate::{
    geometry::Size,
    motion::{Bezier, EASE_OUT},
};

/// The setting's value for no startup animation.
pub const NONE: &str = "none";

/// The built-in animations as `(id, name)`, the default first.
pub const GREETINGS: [(&str, &str); 4] = [("hello", "Hello"), ("boing", "Boing"), ("sparkle", "Sparkle"), ("typewriter", "Typewriter")];

/// The animation with this id, or the default one when it is gone; `None` for "none".
pub fn chosen(id: &str) -> Option<&'static str> {
    if id == NONE {
        return None;
    }
    Some(GREETINGS.iter().find(|(greeting, _)| *greeting == id).unwrap_or(&GREETINGS[0]).0)
}

const LINEAR: Bezier = Bezier(0.0, 0.0, 1.0, 1.0);
/// A springier overshoot than the island's own.
const SPRING: Bezier = Bezier(0.34, 1.56, 0.64, 1.0);
const EASE: Bezier = EASE_OUT;
const FALL: Bezier = Bezier(0.55, 0.0, 1.0, 0.45);
const RISE: Bezier = Bezier(0.0, 0.55, 0.45, 1.0);

/// A value at a moment (ms), and the easing that takes it to the next key.
type Key = (f32, f32, Bezier);

/// The value at `ms` along `keys` (sorted by time): held before the first and after the last.
fn at(keys: &[Key], ms: f32) -> f32 {
    let Some(&(first_ms, first, _)) = keys.first() else { return 0.0 };
    if ms <= first_ms {
        return first;
    }
    for pair in keys.windows(2) {
        let ((from_ms, from, easing), (to_ms, to, _)) = (pair[0], pair[1]);
        if ms < to_ms {
            return from + (to - from) * easing.at((ms - from_ms) / (to_ms - from_ms));
        }
    }
    keys.last().map_or(first, |&(_, last, _)| last)
}

/// One eye of the Hello face (both move alike).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eyes {
    pub opacity: f32,
    /// Width and height, as parts of their resting size.
    pub wide: f32,
    pub tall: f32,
    /// How far they look to the side, in px.
    pub aside: f32,
}

/// A star of the Sparkle sky.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Star {
    /// Its center, as fractions of the pill.
    pub x: f32,
    pub y: f32,
    /// Its size now, in px.
    pub size: f32,
    pub opacity: f32,
    /// Every other star takes the text color rather than the accent.
    pub plain: bool,
}

/// What an animation draws in the pill besides the pill itself.
#[derive(Debug, Clone, PartialEq)]
pub enum Extra {
    None,
    /// A little face: two eyes, and cheeks at this opacity.
    Face {
        eyes: Eyes,
        cheeks: f32,
    },
    Stars(Vec<Star>),
    /// Text typed so far, and whether the caret shows.
    Typed {
        text: String,
        caret: bool,
    },
}

/// How the pill looks at one moment of an animation.
#[derive(Debug, Clone, PartialEq)]
pub struct Pose {
    pub size: Size,
    /// How far down from the screen's edge the pill sits, in px: negative while it drops in.
    pub top: f32,
    pub opacity: f32,
    /// Opacity of the usual glances: hidden until the animation makes way for them.
    pub glances: f32,
    pub extra: Extra,
}

/// How long the animation `id` lasts; `None` for an unknown one.
pub fn duration(id: &str) -> Option<Duration> {
    let ms = match id {
        "hello" => HELLO_MS,
        "boing" => BOING_MS,
        "sparkle" => SPARKLE_MS,
        "typewriter" => typewriter_ms(),
        _ => return None,
    };
    Some(Duration::from_millis(ms as u64))
}

/// The glances stay hidden until `from`, then fade in by `total`.
fn glances_back(ms: f32, total: f32, from: f32) -> f32 {
    ((ms - from) / (total - from)).clamp(0.0, 1.0)
}

const HELLO_MS: f32 = 2300.0;

/// A drop falls from the top of the screen and stretches into the pill with a little wobble; a
/// face appears in it, blinks, looks around, blushes and hops, then gives way to the glances.
fn hello(ms: f32, pill: Size, scale: f32) -> Pose {
    let (w, h) = (pill.width, pill.height);
    let width = at(
        &[(0.0, h, LINEAR), (520.0, h, EASE), (820.0, w * 1.08, EASE), (980.0, w * 0.97, EASE), (1120.0, w, LINEAR), (HELLO_MS, w, LINEAR)],
        ms,
    );
    let top = at(
        &[
            (0.0, -1.1 * h, Bezier(0.5, 0.0, 0.75, 0.0)),
            (380.0, 0.0, LINEAR),
            (1600.0, 0.0, EASE),
            (1680.0, 2.0 * scale, SPRING),
            (1860.0, 0.0, LINEAR),
        ],
        ms,
    );
    let tall = at(
        &[
            (0.0, 1.15, Bezier(0.5, 0.0, 0.75, 0.0)),
            (380.0, 0.8, SPRING),
            (520.0, 1.0, EASE),
            (820.0, 0.88, EASE),
            (980.0, 1.04, EASE),
            (1120.0, 1.0, LINEAR),
            (1600.0, 1.0, EASE),
            (1680.0, 0.92, SPRING),
            (1860.0, 1.0, LINEAR),
        ],
        ms,
    );
    let eyes = Eyes {
        opacity: at(&[(700.0, 0.0, SPRING), (900.0, 1.0, LINEAR), (1900.0, 1.0, LINEAR), (2100.0, 0.0, LINEAR)], ms),
        wide: at(&[(700.0, 0.0, SPRING), (900.0, 1.0, LINEAR)], ms),
        // They open, blink, then squint happily.
        tall: at(
            &[
                (700.0, 0.0, SPRING),
                (900.0, 1.0, LINEAR),
                (1040.0, 1.0, LINEAR),
                (1100.0, 0.1, LINEAR),
                (1170.0, 1.0, LINEAR),
                (1600.0, 1.0, LINEAR),
                (1700.0, 0.35, LINEAR),
            ],
            ms,
        ),
        // They look left, then right.
        aside: at(
            &[
                (1170.0, 0.0, LINEAR),
                (1260.0, -3.0 * scale, EASE),
                (1400.0, -3.0 * scale, EASE),
                (1500.0, 3.0 * scale, EASE),
                (1600.0, 0.0, LINEAR),
            ],
            ms,
        ),
    };
    let cheeks = at(&[(1000.0, 0.0, LINEAR), (1250.0, 0.85, LINEAR), (1900.0, 0.85, LINEAR), (2100.0, 0.0, LINEAR)], ms);
    Pose {
        size: Size { width, height: h * tall },
        top,
        opacity: 1.0,
        glances: glances_back(ms, HELLO_MS, 2050.0),
        extra: Extra::Face { eyes, cheeks },
    }
}

const BOING_MS: f32 = 1700.0;

/// A drop bounces in from the top of the screen, three times smaller each time, then springs wide.
fn boing(ms: f32, pill: Size) -> Pose {
    let (w, h) = (pill.width, pill.height);
    let top = at(
        &[(0.0, -1.1, FALL), (340.0, 0.0, RISE), (520.0, -0.45, FALL), (700.0, 0.0, RISE), (820.0, -0.18, FALL), (940.0, 0.0, LINEAR)],
        ms,
    ) * h;
    let squash = at(
        &[
            (0.0, 1.2, FALL),
            (340.0, 0.7, RISE),
            (520.0, 1.1, FALL),
            (700.0, 0.8, RISE),
            (820.0, 1.0, FALL),
            (940.0, 0.9, EASE),
            (1020.0, 1.0, LINEAR),
        ],
        ms,
    );
    let width = at(&[(1020.0, h, SPRING), (1400.0, w, LINEAR)], ms);
    // Squashed, the drop is as much wider as it is shorter.
    let stretch = if ms < 1020.0 { 1.0 / squash } else { 1.0 };
    Pose {
        size: Size { width: width * stretch, height: h * squash },
        top,
        opacity: 1.0,
        glances: glances_back(ms, BOING_MS, 1350.0),
        extra: Extra::None,
    }
}

const SPARKLE_MS: f32 = 2000.0;

/// Where the stars twinkle, as fractions of the pill; their size at the Normal pill size; and when (ms).
const STARS: [(f32, f32, f32, f32); 7] = [
    (0.18, 0.3, 9.0, 450.0),
    (0.82, 0.62, 11.0, 560.0),
    (0.42, 0.68, 7.0, 680.0),
    (0.64, 0.28, 10.0, 780.0),
    (0.3, 0.55, 6.0, 900.0),
    (0.92, 0.3, 7.0, 1000.0),
    (0.55, 0.5, 12.0, 1120.0),
];

/// The pill unfolds from its middle while little stars twinkle all over it.
fn sparkle(ms: f32, pill: Size, scale: f32) -> Pose {
    let (w, h) = (pill.width, pill.height);
    let grow = at(&[(0.0, 0.6, SPRING), (260.0, 1.0, LINEAR)], ms);
    let width = at(&[(260.0, h, EASE), (700.0, w, LINEAR)], ms);
    let stars = STARS
        .iter()
        .enumerate()
        .map(|(i, &(x, y, size, start))| Star {
            x,
            y,
            size: size * scale * at(&[(start, 0.0, SPRING), (start + 260.0, 1.0, EASE), (start + 620.0, 0.2, LINEAR)], ms),
            opacity: at(&[(start, 0.0, SPRING), (start + 260.0, 1.0, EASE), (start + 620.0, 0.0, LINEAR)], ms),
            plain: i % 2 == 1,
        })
        .collect();
    Pose {
        size: Size { width: width * grow, height: h * grow },
        top: 0.0,
        opacity: at(&[(0.0, 0.0, SPRING), (260.0, 1.0, LINEAR)], ms),
        glances: glances_back(ms, SPARKLE_MS, 1650.0),
        extra: Extra::Stars(stars),
    }
}

pub const TYPEWRITER_TEXT: &str = "hello ♡";
const STEP_MS: f32 = 110.0;
const ERASE_MS: f32 = 45.0;
const HOLD_MS: f32 = 650.0;
const CARET_MS: f32 = 520.0;

fn letters() -> f32 {
    TYPEWRITER_TEXT.chars().count() as f32
}

fn typed_ms() -> f32 {
    300.0 + letters() * STEP_MS
}

fn typewriter_ms() -> f32 {
    typed_ms() + HOLD_MS + letters() * ERASE_MS + 550.0
}

/// How many letters show at `ms`: typed one by one, held, then erased from the last one.
pub fn typed(ms: f32) -> usize {
    let count = TYPEWRITER_TEXT.chars().count();
    let appeared = (((ms - 300.0) / STEP_MS).floor() + 1.0).clamp(0.0, count as f32) as usize;
    let erasing = ms - typed_ms() - HOLD_MS;
    let erased = if erasing < 0.0 { 0 } else { ((erasing / ERASE_MS).floor() as usize + 1).min(count) };
    appeared.min(count - erased)
}

/// The pill opens and types a little hello, letter by letter behind a blinking caret, then erases it.
fn typewriter(ms: f32, pill: Size) -> Pose {
    let total = typewriter_ms();
    let text: String = TYPEWRITER_TEXT.chars().take(typed(ms)).collect();
    let blinking = ms < CARET_MS * ((total - 400.0) / CARET_MS).floor();
    Pose {
        size: Size { width: at(&[(0.0, pill.height, EASE), (300.0, pill.width, LINEAR)], ms), height: pill.height },
        top: 0.0,
        opacity: 1.0,
        glances: glances_back(ms, total, total - 450.0),
        extra: Extra::Typed { text, caret: blinking && (ms % CARET_MS) < CARET_MS / 2.0 },
    }
}

/// How the pill looks `elapsed` into the animation `id`, for a pill that rests at `pill` with
/// content scaled by `scale`; `None` once it is over, or for an unknown animation.
pub fn pose(id: &str, elapsed: Duration, pill: Size, scale: f32) -> Option<Pose> {
    if elapsed >= duration(id)? {
        return None;
    }
    let ms = elapsed.as_secs_f32() * 1000.0;
    Some(match id {
        "hello" => hello(ms, pill, scale),
        "boing" => boing(ms, pill),
        "sparkle" => sparkle(ms, pill, scale),
        _ => typewriter(ms, pill),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::size;

    const PILL: Size = size(200.0, 32.0);

    fn at_ms(id: &str, ms: u64) -> Pose {
        pose(id, Duration::from_millis(ms), PILL, 1.0).unwrap()
    }

    #[test]
    fn picks_the_default_when_the_chosen_one_is_gone() {
        assert_eq!(chosen("boing"), Some("boing"));
        assert_eq!(chosen("one-that-is-gone"), Some("hello"));
        assert_eq!(chosen(NONE), None);
    }

    #[test]
    fn interpolates_between_keys_and_holds_outside_them() {
        let keys = [(100.0, 0.0, LINEAR), (200.0, 10.0, LINEAR), (300.0, 10.0, LINEAR)];
        assert_eq!(at(&keys, 0.0), 0.0);
        assert!((at(&keys, 150.0) - 5.0).abs() < 0.01);
        assert_eq!(at(&keys, 250.0), 10.0);
        assert_eq!(at(&keys, 900.0), 10.0);
        assert_eq!(at(&[], 5.0), 0.0);
    }

    #[test]
    fn every_animation_ends_on_the_resting_pill_and_then_is_over() {
        for (id, _) in GREETINGS {
            let total = duration(id).unwrap();
            let last = pose(id, total - Duration::from_millis(1), PILL, 1.0).unwrap();
            assert!((last.size.width - PILL.width).abs() < 0.5 && (last.size.height - PILL.height).abs() < 0.5, "{id}: {:?}", last.size);
            assert!(last.top.abs() < 0.5 && last.opacity > 0.99 && last.glances > 0.95, "{id}");
            assert_eq!(pose(id, total, PILL, 1.0), None, "{id}");
            // The glances stay hidden while the animation has the pill.
            assert_eq!(at_ms(id, 100).glances, 0.0, "{id}");
        }
        assert_eq!(pose("unknown", Duration::ZERO, PILL, 1.0), None);
    }

    #[test]
    fn hello_drops_in_as_a_circle_then_shows_its_face() {
        let start = at_ms("hello", 0);
        assert!(start.top < -30.0 && (start.size.width - 32.0).abs() < 0.01);
        let Extra::Face { eyes, cheeks } = at_ms("hello", 1300).extra else { panic!("no face") };
        assert!(eyes.opacity > 0.99 && eyes.aside < 0.0 && cheeks > 0.8);
        let Extra::Face { eyes, .. } = at_ms("hello", 1100).extra else { panic!("no face") };
        assert!(eyes.tall < 0.2, "blinking");
    }

    #[test]
    fn boing_bounces_lower_each_time() {
        let heights: Vec<f32> = [0, 520, 820].iter().map(|&ms| at_ms("boing", ms).top).collect();
        assert!(heights[0] < heights[1] && heights[1] < heights[2] && heights[2] < 0.0, "{heights:?}");
        assert_eq!(at_ms("boing", 340).top, 0.0);
        assert!(at_ms("boing", 340).size.width > 32.0, "squashed on landing");
    }

    #[test]
    fn the_typewriter_types_then_erases() {
        assert_eq!(typed(0.0), 0);
        assert_eq!(typed(300.0), 1);
        assert_eq!(typed(300.0 + 3.0 * STEP_MS), 4);
        assert_eq!(typed(typed_ms() + 100.0), 7);
        assert_eq!(typed(typed_ms() + HOLD_MS), 6);
        assert_eq!(typed(typewriter_ms()), 0);
        let Extra::Typed { text, .. } = at_ms("typewriter", 700).extra else { panic!("nothing typed") };
        assert_eq!(text, "hell");
    }

    #[test]
    fn stars_twinkle_one_after_another() {
        let Extra::Stars(stars) = at_ms("sparkle", 710).extra else { panic!("no stars") };
        assert_eq!(stars.len(), 7);
        assert!(stars[0].opacity > 0.9 && stars[6].opacity == 0.0);
        assert!(stars[1].plain && !stars[0].plain);
    }
}
