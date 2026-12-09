//! The built-in widgets, one module each.

pub mod clock;
pub mod stats;

use gpui_kit::{Hsla, Rgba, rgb};

/// A palette color (0xRRGGBB) as GPUI takes it.
pub fn color(rgb_value: u32) -> Hsla {
    rgb(rgb_value).into()
}

/// `over` at `amount` (0–1) on `base`: what CSS's `color-mix` gave the old stylesheet.
pub fn mix(over: u32, base: u32, amount: f32) -> Hsla {
    let channel = |shift: u32| {
        let (o, b) = (((over >> shift) & 0xff) as f32, ((base >> shift) & 0xff) as f32);
        (b + (o - b) * amount) / 255.0
    };
    Rgba { r: channel(16), g: channel(8), b: channel(0), a: 1.0 }.into()
}

/// `rgb_value` at `alpha` opacity.
pub fn faded(rgb_value: u32, alpha: f32) -> Hsla {
    let mut color: Hsla = rgb(rgb_value).into();
    color.a = alpha;
    color
}
