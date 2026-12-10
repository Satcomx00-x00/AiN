//! What is playing, with its controls: the track, who plays it, its cover, and a tint taken from the cover.

use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use ain_core::features::media::{Control, Track, TrackChanged};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui_kit::{
    App, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, RenderImage, SharedString,
    StatefulInteractiveElement, Styled, Window, div, img, px, transparent_black,
};
use image::{
    Frame,
    imageops::{self, FilterType},
};

use crate::{
    app::Ain,
    options::{Field, Kind},
    ui::{self, Look, color},
    widget::{self, Art, Glance, Mark, Meta, Tick, Widget, mount},
};

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    panel_height: Some(PANEL),
    options: &[
        Field::new("wide", "Expand the pill while playing", Kind::Toggle(true)),
        Field::new("tint", "Tint with the album art", Kind::Toggle(true)),
    ],
    ..Meta::new("media", "Now playing", "What's playing, with controls.", NOTE, |cx| mount(cx, MediaView::new))
};

const NOTE: &str = r#"<path d="M6 12.25V3.5l7-1.5v8.75"/><circle cx="4.25" cy="12.25" r="1.75"/><circle cx="11.25" cy="10.75" r="1.75"/>"#;
const PLAY: &str =
    r#"<path d="M5.25 3.4v9.2a.6.6 0 0 0 .9.5l7.3-4.6a.6.6 0 0 0 0-1L6.15 2.9a.6.6 0 0 0-.9.5z" fill="currentColor" stroke="none"/>"#;
const PAUSE: &str = r#"<path d="M5.5 3.5v9M10.5 3.5v9" stroke-width="2.25"/>"#;
const PREVIOUS: &str = r#"<path d="M12 3.75v8.5L6 8zM4 3.5v9" fill="currentColor"/>"#;
const NEXT: &str = r#"<path d="M4 3.75v8.5L10 8zM12 3.5v9" fill="currentColor"/>"#;

/// The pill widens while music plays, leaving room for this much of the title.
const GLANCE_CHARS: usize = 24;
/// The open panel is a little taller than usual: the cover and the controls need the room.
const PANEL: f32 = 168.0;
/// The cover's side in the tab, in px.
const COVER: f32 = 84.0;
/// The cover is kept at twice its drawn size, for sharp screens.
const COVER_PIXELS: u32 = 168;
/// The cover is shrunk to this many pixels a side before its color is read.
const SAMPLE: u32 = 24;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// Where playback is now, extrapolated from the last report while playing.
pub fn position(track: &Track, now: u64) -> u64 {
    if !track.playing {
        return track.position_ms;
    }
    let at = track.position_ms + now.saturating_sub(track.measured_at);
    if track.duration_ms > 0 { at.min(track.duration_ms) } else { at }
}

/// 83 000 → "1:23", 3 723 000 → "1:02:03".
pub fn elapsed(ms: u64) -> String {
    let seconds = ms / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// `text`, cut to `max` characters with an ellipsis when longer.
pub fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

/// Hue 0–360, saturation and lightness 0–1.
pub type Hsl = (f32, f32, f32);

/// A color from its red, green and blue, each 0–255.
pub fn to_hsl(r: f32, g: f32, b: f32) -> Hsl {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (lightness, spread) = ((max + min) / 2.0, max - min);
    if spread == 0.0 {
        return (0.0, 0.0, lightness);
    }
    let saturation = spread / (1.0 - (2.0 * lightness - 1.0).abs());
    let sixth = if max == r {
        ((g - b) / spread) % 6.0
    } else if max == g {
        (b - r) / spread + 2.0
    } else {
        (r - g) / spread + 4.0
    };
    ((sixth * 60.0 + 360.0) % 360.0, saturation, lightness)
}

/// A color as 0xRRGGBB.
pub fn to_rgb((hue, saturation, lightness): Hsl) -> u32 {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sixth = hue.rem_euclid(360.0) / 60.0;
    let second = chroma * (1.0 - (sixth % 2.0 - 1.0).abs());
    let (r, g, b) = match sixth as u32 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let channel = |part: f32| ((part + lightness - chroma / 2.0).clamp(0.0, 1.0) * 255.0).round() as u32;
    channel(r) << 16 | channel(g) << 8 | channel(b)
}

/// Below this saturation a color is gray, and stays gray.
const GRAY: f32 = 0.08;

/// Lifts a color so it glows on black: saturated and mid-bright, unless it is essentially gray.
pub fn vivid((hue, saturation, lightness): Hsl) -> Hsl {
    let saturation = if saturation < GRAY { saturation } else { saturation.max(0.55) };
    (hue.round(), (saturation * 100.0).round() / 100.0, (lightness.clamp(0.55, 0.68) * 100.0).round() / 100.0)
}

/// The most characteristic color of an RGBA pixel buffer, as 0xRRGGBB: colorful, mid-tone pixels
/// count most, so a cover's accent wins over its background. `None` for a fully transparent image.
pub fn pick_color(rgba: &[u8]) -> Option<u32> {
    let (mut weighted, mut weight) = ([0.0f32; 3], 0.0f32);
    let (mut plain, mut count) = ([0.0f32; 3], 0.0f32);
    for pixel in rgba.as_chunks::<4>().0 {
        if pixel[3] < 128 {
            continue;
        }
        let rgb = [pixel[0] as f32, pixel[1] as f32, pixel[2] as f32];
        let (_, saturation, lightness) = to_hsl(rgb[0], rgb[1], rgb[2]);
        let w = saturation * saturation * (1.0 - (lightness - 0.5).abs() * 2.0);
        for channel in 0..3 {
            weighted[channel] += rgb[channel] * w;
            plain[channel] += rgb[channel];
        }
        (weight, count) = (weight + w, count + 1.0);
    }
    if count == 0.0 {
        return None;
    }
    // Too little color to trust the weighting: fall back to the plain average.
    let [r, g, b] = if weight > count * 0.02 { weighted.map(|sum| sum / weight) } else { plain.map(|sum| sum / count) };
    Some(to_rgb(vivid(to_hsl(r, g, b))))
}

/// A track's cover, ready to draw, with the color it gives the island.
struct Cover {
    image: Arc<RenderImage>,
    ambient: Option<u32>,
    /// Whether it was ever drawn: only then does the window hold a copy to free.
    drawn: bool,
}

/// The cover inside a `data:` URL, cropped to a square; `None` when it can't be read.
fn decode(url: &str) -> Option<Cover> {
    let (_, payload) = url.split_once(";base64,")?;
    let bytes = STANDARD.decode(payload.trim()).ok()?;
    let picture = image::load_from_memory(&bytes).ok()?.into_rgba8();
    let side = picture.width().min(picture.height());
    if side == 0 {
        return None;
    }
    let ambient = pick_color(imageops::resize(&picture, SAMPLE, SAMPLE, FilterType::Triangle).as_raw());
    let square = imageops::crop_imm(&picture, (picture.width() - side) / 2, (picture.height() - side) / 2, side, side).to_image();
    let mut shown = if side > COVER_PIXELS { imageops::resize(&square, COVER_PIXELS, COVER_PIXELS, FilterType::Triangle) } else { square };
    // GPUI draws from blue, green, red, alpha.
    for pixel in shown.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Cover { image: Arc::new(RenderImage::new(vec![Frame::new(shown)])), ambient, drawn: false })
}

pub struct MediaView {
    track: Option<Track>,
    /// Unix time in milliseconds, as of the last beat or change.
    now: u64,
    /// The artwork key of the cover shown, or being read.
    art_key: String,
    cover: Option<Cover>,
    /// Covers no longer shown, which the window frees when it next draws.
    retired: Vec<Arc<RenderImage>>,
    /// The "Tint with the album art" option, kept here because `ambient` can't read the settings.
    tint: bool,
}

fn tint(cx: &App) -> bool {
    cx.global::<Ain>().settings.flag(META.id, "tint", true)
}

impl MediaView {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut view = Self { track: None, now: now_ms(), art_key: String::new(), cover: None, retired: Vec::new(), tint: tint(cx) };
        let playing = cx.global::<Ain>().services.media.state();
        view.show(playing, cx);
        widget::follow::<TrackChanged, _>(cx, |view, TrackChanged(track), cx| {
            view.show(track, cx);
            cx.notify();
        });
        cx.observe_global::<Ain>(|view, cx| {
            if view.tint != tint(cx) {
                view.tint = !view.tint;
                cx.notify();
            }
        })
        .detach();
        view
    }

    /// Takes in the track the player reports, and reads its cover when that changed.
    fn show(&mut self, track: Option<Track>, cx: &mut Context<Self>) {
        let key = track.as_ref().map(|track| track.artwork_key.clone()).unwrap_or_default();
        self.track = track;
        self.now = now_ms();
        if key != self.art_key {
            self.read_cover(key, cx);
        }
    }

    /// Reads the cover for `key` off the main thread; the one shown stays until it is ready.
    fn read_cover(&mut self, key: String, cx: &mut Context<Self>) {
        self.art_key = key.clone();
        let url = if key.is_empty() { None } else { cx.global::<Ain>().services.media.artwork() };
        let Some(url) = url else { return self.set_cover(None) };
        let decoding = cx.background_executor().spawn(async move { decode(&url) });
        cx.spawn(async move |view, cx| {
            let cover = decoding.await;
            // A newer track may have come meanwhile: its cover wins, whichever is read first.
            let _ = view.update(cx, |view, cx| {
                if view.art_key == key {
                    view.set_cover(cover);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn set_cover(&mut self, cover: Option<Cover>) {
        if let Some(old) = std::mem::replace(&mut self.cover, cover)
            && old.drawn
        {
            self.retired.push(old.image);
        }
    }

    fn act(&mut self, control: Control, cx: &mut Context<Self>) {
        // Play and pause show at once, before the player confirms.
        if control == Control::Toggle
            && let Some(track) = &mut self.track
        {
            let now = now_ms();
            (track.position_ms, track.measured_at) = (position(track, now), now);
            track.playing = !track.playing;
            self.now = now;
            cx.notify();
        }
        // A refused control (no player left) changes nothing: there is nothing to say.
        let _ = cx.global::<Ain>().services.media.control(control);
    }
}

impl Widget for MediaView {
    fn glance(&self, _: u64, cx: &App) -> Option<Glance> {
        let track = self.track.as_ref().filter(|track| track.playing)?;
        let wide = cx.global::<Ain>().settings.flag(META.id, "wide", true);
        let art = self.cover.as_ref().map(|cover| Art(Arc::clone(&cover.image)));
        Some(Glance { mark: Some(Mark::Eq), wide, art, ..Glance::text(clip(&track.title, GLANCE_CHARS)) })
    }

    fn tick(&mut self, tick: Tick, cx: &mut Context<Self>) {
        if tick.visible && self.track.is_some() {
            self.now = tick.now;
            cx.notify();
        }
    }

    fn ambient(&self) -> Option<u32> {
        self.cover.as_ref().filter(|_| self.tint).and_then(|cover| cover.ambient)
    }
}

impl Render for MediaView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.retired.drain(..) {
            // Nothing to do if the window no longer holds it.
            let _ = window.drop_image(image);
        }
        let look = Look::of(cx);
        let Some(track) = self.track.clone() else {
            return div().flex().justify_center().text_size(px(12.0)).text_color(look.muted).child("Nothing playing");
        };
        let accent = self.ambient().map_or(look.accent, color);
        let at = position(&track, self.now);
        let part = if track.duration_ms > 0 { at as f32 / track.duration_ms as f32 } else { 0.0 };
        let total = if track.duration_ms > 0 { elapsed(track.duration_ms) } else { String::new() };
        let by = [track.artist.as_str(), track.app.as_str()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
        let line = |text: String| -> SharedString { text.into() };

        let cover = div().size(px(COVER)).flex_none().flex().items_center().justify_center().rounded(px(12.0)).bg(look.track);
        let cover = match &mut self.cover {
            Some(shown) => {
                shown.drawn = true;
                cover.child(img(shown.image.clone()).size(px(COVER)).rounded(px(12.0)))
            }
            None => cover.child(ui::icon(NOTE).size(px(28.0)).text_color(look.muted)),
        };
        let control = |id: &'static str, markup: &'static str, control: Control| {
            ui::round_button(id, 36.0, &look)
                .bg(transparent_black())
                .hover(move |button| button.bg(look.hover))
                .child(ui::icon(markup).size(px(16.0)).text_color(look.fg))
                .on_click(cx.listener(move |view, _, _, cx| view.act(control, cx)))
        };
        let toggle = ui::round_button("toggle", 44.0, &look)
            .bg(accent)
            .hover(move |button| button.bg(accent.opacity(0.85)))
            .child(ui::icon(if track.playing { PAUSE } else { PLAY }).size(px(18.0)).text_color(look.on_accent))
            .on_click(cx.listener(|view, _, _, cx| view.act(Control::Toggle, cx)));

        div().flex().items_center().gap(px(16.0)).child(cover).child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div().truncate().text_size(px(15.0)).line_height(px(18.0)).font_weight(FontWeight::SEMIBOLD).child(line(track.title)),
                )
                .child(div().truncate().text_size(px(12.0)).line_height(px(15.0)).text_color(look.muted).child(line(by)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .mt(px(6.0))
                        .text_size(px(11.0))
                        .line_height(px(12.0))
                        .text_color(look.muted)
                        .child(line(elapsed(at)))
                        .child(div().flex_1().child(ui::bar(part, 3.0, accent, &look)))
                        .child(line(total)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(12.0))
                        .mt(px(4.0))
                        .child(control("previous", PREVIOUS, Control::Previous))
                        .child(toggle)
                        .child(control("next", NEXT, Control::Next)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 100_000;

    fn song() -> Track {
        Track {
            title: "Hurry Up, We're Dreaming Tonight".into(),
            artist: "M83".into(),
            album: String::new(),
            app: "Spotify".into(),
            playing: true,
            position_ms: 30_000,
            duration_ms: 240_000,
            measured_at: NOW,
            artwork_key: "k1".into(),
        }
    }

    #[test]
    fn playback_moves_on_between_reports_while_playing() {
        assert_eq!(elapsed(position(&song(), NOW)), "0:30");
        assert_eq!(elapsed(position(&song(), NOW + 30_000)), "1:00");
        // Never past the end, nor back before the report.
        assert_eq!(position(&song(), NOW + 900_000), 240_000);
        assert_eq!(position(&song(), NOW - 5_000), 30_000);
        let paused = Track { playing: false, ..song() };
        assert_eq!(position(&paused, NOW + 99_000), 30_000);
    }

    #[test]
    fn a_stream_with_no_known_length_keeps_counting() {
        let stream = Track { duration_ms: 0, ..song() };
        assert_eq!(elapsed(position(&stream, NOW + 5_000)), "0:35");
        assert_eq!(position(&stream, NOW + 900_000), 930_000);
    }

    #[test]
    fn shows_time_as_minutes_and_seconds_with_hours_when_needed() {
        assert_eq!(elapsed(0), "0:00");
        assert_eq!(elapsed(83_000), "1:23");
        assert_eq!(elapsed(240_000), "4:00");
        assert_eq!(elapsed(3_723_000), "1:02:03");
    }

    #[test]
    fn clips_a_long_title_for_the_pill() {
        assert_eq!(clip(&song().title, GLANCE_CHARS), "Hurry Up, We're Dreamin…");
        assert_eq!(clip("Radio", GLANCE_CHARS), "Radio");
        // No space left dangling before the ellipsis.
        assert_eq!(clip("One two three", 8), "One two…");
    }

    #[test]
    fn finds_the_hue_of_whichever_channel_is_strongest() {
        assert_eq!(to_hsl(0.0, 255.0, 0.0), (120.0, 1.0, 0.5));
        assert_eq!(to_hsl(0.0, 0.0, 255.0), (240.0, 1.0, 0.5));
        assert_eq!(to_hsl(255.0, 0.0, 255.0).0, 300.0);
        assert_eq!(to_hsl(128.0, 128.0, 128.0).1, 0.0);
    }

    #[test]
    fn turns_a_hue_back_into_red_green_and_blue() {
        assert_eq!(to_rgb((0.0, 1.0, 0.5)), 0xff0000);
        assert_eq!(to_rgb((120.0, 1.0, 0.5)), 0x00ff00);
        assert_eq!(to_rgb((240.0, 1.0, 0.5)), 0x0000ff);
        assert_eq!(to_rgb((360.0, 1.0, 0.5)), 0xff0000);
        assert_eq!(to_rgb((0.0, 0.0, 1.0)), 0xffffff);
    }

    /// A picked color, back as hue, saturation and lightness.
    fn picked(rgba: &[u8]) -> Hsl {
        let rgb = pick_color(rgba).unwrap();
        to_hsl((rgb >> 16) as f32, (rgb >> 8 & 0xff) as f32, (rgb & 0xff) as f32)
    }

    fn close(a: f32, b: f32, within: f32) -> bool {
        (a - b).abs() <= within
    }

    #[test]
    fn a_transparent_image_has_no_color() {
        assert_eq!(pick_color(&[0; 8]), None);
        assert_eq!(pick_color(&[]), None);
        assert_eq!(pick_color(&[255, 0, 0, 127]), None);
    }

    #[test]
    fn lifts_a_dark_color_until_it_glows() {
        let (hue, saturation, lightness) = picked(&[0, 200, 80, 255]);
        assert!(close(hue, 144.0, 1.0) && close(saturation, 1.0, 0.02) && close(lightness, 0.55, 0.01), "{hue} {saturation} {lightness}");
        // A pale color is pulled down, and a washed-out one saturated.
        let (_, saturation, lightness) = picked(&[230, 220, 250, 255]);
        assert!(saturation >= 0.53 && close(lightness, 0.68, 0.01), "{saturation} {lightness}");
    }

    #[test]
    fn the_accent_wins_over_a_dull_background() {
        // Three near-black pixels and a gray one around a single orange one.
        let cover = [[10, 10, 12, 255], [10, 10, 12, 255], [128, 128, 128, 255], [255, 140, 0, 255], [10, 10, 12, 255]].concat();
        let (hue, saturation, _) = picked(&cover);
        assert!(close(hue, 33.0, 2.0) && saturation > 0.9, "{hue} {saturation}");
    }

    #[test]
    fn gray_stays_gray() {
        let (_, saturation, lightness) = picked(&[40, 40, 40, 255]);
        assert!(saturation < GRAY && close(lightness, 0.55, 0.01), "{saturation} {lightness}");
    }

    #[test]
    fn reads_a_cover_out_of_a_data_url() {
        let mut png = Vec::new();
        let wide = image::RgbaImage::from_pixel(4, 2, image::Rgba([0, 200, 80, 255]));
        image::DynamicImage::ImageRgba8(wide).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let cover = decode(&format!("data:image/png;base64,{}", STANDARD.encode(&png))).unwrap();
        assert_eq!(cover.ambient, pick_color(&[0, 200, 80, 255]));
        // Cropped to a square, and stored blue first.
        assert_eq!(cover.image.as_bytes(0), Some(&[80, 200, 0, 255].repeat(4)[..]));
    }

    #[test]
    fn artwork_that_cant_be_read_is_none() {
        assert!(decode("data:image/png;base64,ART").is_none());
        assert!(decode("data:image/png;base64,!!").is_none());
        assert!(decode("https://example.com/cover.png").is_none());
    }
}
