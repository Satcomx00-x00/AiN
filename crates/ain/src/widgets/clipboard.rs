//! Recently copied text and images, kept in memory only: click a clip to copy it again.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use ain_core::{features::clipboard::Clip, popup::Surface};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui_kit::{
    AnyElement, AppContext, Context, FontWeight, Hsla, InteractiveElement, IntoElement, ObjectFit, ParentElement, Render, RenderImage,
    Rgba, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, div, hsla, img, px,
};
use image::Frame;

use crate::{
    app::Ain,
    options::{Field, Kind},
    ui::{self, Look, faded},
    widget::{Command, Meta, Tick, Widget, mount},
};

pub const META: Meta = Meta {
    tab: true,
    overview: Some("clipboard"),
    options: &[Field::new("paste", "Paste after choosing", Kind::Toggle(true))],
    commands: &[Command {
        id: "history",
        label: "Clipboard history",
        description: "Pick something copied and paste it.",
        // Win+B itself belongs to Windows (it focuses the tray), so the default adds Shift.
        shortcut: Some("Super+Shift+KeyB"),
        surface: Surface::Popup,
    }],
    ..Meta::new(
        "clipboard",
        "Clipboard",
        "Recently copied text and images, kept in memory only.",
        r#"<rect x="3.25" y="3" width="9.5" height="11.25" rx="2"/><path d="M6 3V2.25h4V3M5.75 7.5h4.5M5.75 10.25h3"/>"#,
        |cx| {
            mount(cx, |cx| {
                // Read at once, so the tab is not empty until its first beat.
                let mut view = ClipboardView { clips: Vec::new(), thumbs: Thumbs::default(), flashes: Vec::new(), serial: 0 };
                view.reload(cx);
                view
            })
        },
    )
};

/// How long a clip says "Copied" (or "Failed") after a click.
const FLASH: Duration = Duration::from_millis(1400);

const URL: &str =
    r#"<path d="M6.75 9.25l2.5-2.5M7.25 4.75l.9-.9a2.5 2.5 0 0 1 3.5 3.5l-.9.9M8.75 11.25l-.9.9a2.5 2.5 0 0 1-3.5-3.5l.9-.9"/>"#;
const EMAIL: &str = r#"<circle cx="8" cy="8" r="2.25"/><path d="M10.25 8v.9a1.85 1.85 0 0 0 3.7 0V8a5.95 5.95 0 1 0-2.3 4.7"/>"#;
const NUMBER: &str = r#"<path d="M6.25 2.75l-1.5 10.5M11.25 2.75l-1.5 10.5M3.25 6h10M2.75 10h10"/>"#;
const CODE: &str = r#"<path d="M5.5 4.5L2 8l3.5 3.5M10.5 4.5L14 8l-3.5 3.5"/>"#;
const TEXT: &str = r#"<path d="M3 4.5h10M3 8h10M3 11.5h6"/>"#;

/// What a clip looks like, to pick its badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipKind {
    Url,
    Email,
    Color,
    Number,
    Code,
    Text,
}

/// The inside of `name(…)` or `namea(…)`, whatever the case of the name.
fn call<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let head = text.get(..name.len()).filter(|head| head.eq_ignore_ascii_case(name))?;
    let rest = &text[head.len()..];
    let rest = rest.strip_prefix(['a', 'A']).unwrap_or(rest);
    rest.strip_prefix('(')?.strip_suffix(')')
}

/// A CSS color as people copy them: "#rgb", "#rgba", "#rrggbb", "#rrggbbaa", or `rgb(…)`/`hsl(…)`
/// holding only numbers and their separators.
fn is_color(text: &str) -> bool {
    if let Some(hex) = text.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    call(text, "rgb")
        .or_else(|| call(text, "hsl"))
        .is_some_and(|inside| !inside.is_empty() && inside.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || ".,%/".contains(c)))
}

/// One address: something, an "@", and a domain with a dot inside it; no spaces.
fn is_email(text: &str) -> bool {
    let Some((name, domain)) = text.split_once('@') else { return false };
    let dotted = domain.char_indices().any(|(at, c)| c == '.' && at > 0 && at + 1 < domain.len());
    !name.is_empty() && dotted && !domain.contains('@') && !text.contains(char::is_whitespace)
}

pub fn kind_of(text: &str) -> ClipKind {
    let text = text.trim();
    let scheme = |scheme: &str| text.get(..scheme.len()).is_some_and(|head| head.eq_ignore_ascii_case(scheme)) && text.len() > scheme.len();
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    if is_color(text) {
        ClipKind::Color
    } else if (scheme("http://") || scheme("https://")) && !text.contains(char::is_whitespace) {
        ClipKind::Url
    } else if is_email(text) {
        ClipKind::Email
    } else if digits.contains(|c: char| c.is_ascii_digit())
        && digits.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || c == '.' || c == ',')
    {
        ClipKind::Number
    } else if text.contains('\n') && text.contains(['{', '}', ';', '=', '<', '>', '(', ')']) {
        ClipKind::Code
    } else {
        ClipKind::Text
    }
}

/// A clip on one line, at most `max` characters long.
pub fn preview(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > max { format!("{}…", line.chars().take(max.saturating_sub(1)).collect::<String>()) } else { line }
}

/// What a clip is, in words: its text on one line, or the size of its image.
pub fn describe(clip: &Clip, max: usize) -> String {
    match &clip.image {
        Some(image) => format!("Image · {} × {}", image.width, image.height),
        None => preview(&clip.text, max),
    }
}

/// The picture inside a PNG `data:` URL, as GPUI draws it; `None` when it can't be read.
fn thumb(url: &str) -> Option<Arc<RenderImage>> {
    let (_, payload) = url.split_once(";base64,")?;
    let mut picture = image::load_from_memory(&STANDARD.decode(payload.trim()).ok()?).ok()?.into_rgba8();
    if picture.width() == 0 || picture.height() == 0 {
        return None;
    }
    // GPUI draws from blue, green, red, alpha.
    for pixel in picture.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(picture)])))
}

/// The small pictures of the image clips a list shows, by clip id, read once each.
#[derive(Default)]
pub struct Thumbs {
    shown: HashMap<u32, Arc<RenderImage>>,
    /// Pictures of clips no longer listed, which the window frees when it next draws.
    retired: Vec<Arc<RenderImage>>,
}

impl Thumbs {
    /// Follows the history: reads the pictures of new image clips, lets go of those of clips gone.
    pub fn follow(&mut self, clips: &[Clip]) {
        let gone: Vec<u32> = self.shown.keys().copied().filter(|id| !clips.iter().any(|clip| clip.id == *id)).collect();
        for id in gone {
            self.retired.extend(self.shown.remove(&id));
        }
        for clip in clips {
            if let (Some(image), false) = (&clip.image, self.shown.contains_key(&clip.id))
                && let Some(picture) = thumb(&image.thumb)
            {
                self.shown.insert(clip.id, picture);
            }
        }
    }

    /// Frees what the window still holds of pictures no longer shown: call it when drawing.
    pub fn tidy(&mut self, window: &mut Window) {
        for picture in self.retired.drain(..) {
            // Nothing to do if the window never drew it.
            let _ = window.drop_image(picture);
        }
    }
}

/// A clip's mark: the image itself, small, or the badge of its text.
pub fn mark(clip: &Clip, thumbs: &Thumbs, look: &Look) -> AnyElement {
    match thumbs.shown.get(&clip.id).filter(|_| clip.image.is_some()) {
        Some(picture) => img(Arc::clone(picture))
            .size(px(20.0))
            .flex_none()
            .rounded(px(6.0))
            .object_fit(ObjectFit::Cover)
            .border_1()
            .border_color(faded(look.palette.fg, 0.22))
            .into_any_element(),
        None => badge(&clip.text, look).into_any_element(),
    }
}

/// How long ago, from milliseconds: "now", "42s", "5m", "3h", "2d".
pub fn ago(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        0..10 => "now".into(),
        10..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86_400),
    }
}

/// The line over the list.
pub fn heading(clips: usize) -> String {
    if clips > 0 { format!("{clips} RECENT") } else { "HISTORY".into() }
}

/// A number of a color function: plain, or a percentage of `whole`.
fn part(text: &str, whole: f32) -> Option<f32> {
    match text.strip_suffix('%') {
        Some(percent) => percent.parse::<f32>().ok().map(|n| n / 100.0 * whole),
        None => text.parse().ok(),
    }
}

/// The color a clip names, to draw its swatch; `None` for what `is_color` lets through but isn't one.
pub fn color_of(text: &str) -> Option<Hsla> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        if !hex.is_ascii() || !matches!(hex.len(), 3 | 4 | 6 | 8) {
            return None;
        }
        // Short forms double each digit: "#0af" is "#00aaff".
        let wide = matches!(hex.len(), 6 | 8);
        let digit = |at: usize| u8::from_str_radix(&hex[at..=at], 16).ok().map(f32::from);
        let channel = |i: usize| {
            if wide { Some((digit(i * 2)? * 16.0 + digit(i * 2 + 1)?) / 255.0) } else { Some(digit(i)? * 17.0 / 255.0) }
        };
        let alpha = if matches!(hex.len(), 4 | 8) { channel(3)? } else { 1.0 };
        return Some(Rgba { r: channel(0)?, g: channel(1)?, b: channel(2)?, a: alpha }.into());
    }
    let numbers =
        |inside: &str| inside.split([' ', ',', '/', '\t', '\n']).filter(|part| !part.is_empty()).map(str::to_string).collect::<Vec<_>>();
    if let Some(inside) = call(text, "rgb") {
        let parts = numbers(inside);
        let [r, g, b, rest @ ..] = parts.as_slice() else { return None };
        let alpha = rest.first().map_or(Some(1.0), |a| part(a, 1.0))?;
        let channel = |text: &str| part(text, 255.0).map(|n| (n / 255.0).clamp(0.0, 1.0));
        return Some(Rgba { r: channel(r)?, g: channel(g)?, b: channel(b)?, a: alpha.clamp(0.0, 1.0) }.into());
    }
    let parts = numbers(call(text, "hsl")?);
    let [h, s, l, rest @ ..] = parts.as_slice() else { return None };
    let alpha = rest.first().map_or(Some(1.0), |a| part(a, 1.0))?;
    let unit = |text: &str| part(text, 1.0).map(|n| if text.ends_with('%') { n } else { n / 100.0 }.clamp(0.0, 1.0));
    Some(hsla(h.parse::<f32>().ok()?.rem_euclid(360.0) / 360.0, unit(s)?, unit(l)?, alpha.clamp(0.0, 1.0)))
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// A clip that was just clicked, and whether copying it worked.
struct Flash {
    clip: u32,
    ok: bool,
    /// Which click this is, so only its own timeout ends it.
    id: u64,
}

pub struct ClipboardView {
    /// The history as last read, newest first.
    clips: Vec<Clip>,
    thumbs: Thumbs,
    flashes: Vec<Flash>,
    /// Clicks so far.
    serial: u64,
}

impl ClipboardView {
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.clips = cx.global::<Ain>().services.clipboard.items();
        self.thumbs.follow(&self.clips);
        cx.notify();
    }

    /// Puts the clip back on the clipboard, text or image, says how it went on its row, then
    /// shows its age again.
    fn copy(&mut self, clip: u32, cx: &mut Context<Self>) {
        let clipboard = Arc::clone(&cx.global::<Ain>().services.clipboard);
        self.serial += 1;
        let id = self.serial;
        // Off the main thread: another app may be holding the system clipboard.
        let copying = cx.background_spawn(async move { clipboard.restore(clip).is_ok() });
        cx.spawn(async move |view, cx| {
            let ok = copying.await;
            let shown = view.update(cx, |view, cx| {
                view.flashes.retain(|flash| flash.clip != clip);
                view.flashes.push(Flash { clip, ok, id });
                // Copying moved the clip to the front.
                view.reload(cx);
            });
            if shown.is_err() {
                return;
            }
            cx.background_executor().timer(FLASH).await;
            view.update(cx, |view, cx| {
                view.flashes.retain(|flash| flash.id != id);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Widget for ClipboardView {
    fn tick(&mut self, tick: Tick, cx: &mut Context<Self>) {
        // The history is only read while someone looks at it.
        if tick.visible {
            self.reload(cx);
        }
    }
}

/// A small square telling what a clip is: a color swatch, or an icon for links, code, numbers…
pub(crate) fn badge(text: &str, look: &Look) -> impl IntoElement {
    let square = div().size(px(20.0)).flex_none().rounded(px(6.0)).flex().items_center().justify_center();
    let kind = kind_of(text);
    if let (ClipKind::Color, Some(color)) = (kind, color_of(text)) {
        return square.bg(color).border_1().border_color(faded(look.palette.fg, 0.22));
    }
    let markup = match kind {
        ClipKind::Url => URL,
        ClipKind::Email => EMAIL,
        ClipKind::Number => NUMBER,
        ClipKind::Code => CODE,
        ClipKind::Color | ClipKind::Text => TEXT,
    };
    square.bg(look.track).child(ui::icon(markup).size(px(12.0)).text_color(look.muted))
}

impl Render for ClipboardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.thumbs.tidy(window);
        let look = Look::of(cx);
        let now = now_ms();
        let (hover, fg) = (look.hover, look.fg);

        let clear = (!self.clips.is_empty()).then(|| {
            div()
                .id("clear")
                .mr(px(-8.0))
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(10.0))
                .text_size(px(11.5))
                .text_color(look.muted)
                .cursor_pointer()
                .hover(move |clear| clear.bg(hover).text_color(fg))
                .on_click(cx.listener(|view, _, _, cx| {
                    cx.global::<Ain>().services.clipboard.clear();
                    view.reload(cx);
                }))
                .child("Clear")
        });
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(18.0))
            .child(ui::eyebrow(heading(self.clips.len()), &look))
            .children(clear);

        let body = if self.clips.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(look.muted)
                .child("Copy some text or an image — it shows up here.")
                .into_any_element()
        } else {
            let rows = self.clips.iter().enumerate().map(|(index, clip)| {
                let flash = self.flashes.iter().find(|flash| flash.clip == clip.id).map(|flash| flash.ok);
                let meta = div().flex_none().text_size(px(11.0));
                let meta = match flash {
                    Some(true) => meta.font_weight(FontWeight::SEMIBOLD).text_color(look.ok).child("Copied"),
                    Some(false) => meta.font_weight(FontWeight::SEMIBOLD).text_color(look.hot).child("Failed"),
                    None => meta.text_color(look.muted).child(SharedString::from(ago(now.saturating_sub(clip.copied_at)))),
                };
                let row = div()
                    .id(("clip", index))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(9.0))
                    .px(px(6.0))
                    .py(px(5.0))
                    .rounded(px(9.0))
                    .cursor_pointer()
                    .hover(move |row| row.bg(hover));
                let row = match flash {
                    Some(true) => row.bg(faded(look.palette.ok, 0.14)),
                    Some(false) => row.bg(faded(look.palette.hot, 0.14)),
                    None => row,
                };
                let id = clip.id;
                row.on_click(cx.listener(move |view, _, _, cx| view.copy(id, cx)))
                    .child(mark(clip, &self.thumbs, &look))
                    .child(div().flex_1().min_w_0().text_size(px(12.5)).truncate().child(SharedString::from(describe(clip, 80))))
                    .child(meta)
            });
            // Rows reach a little past the heading on both sides, so their text lines up with it.
            div()
                .id("clips")
                .flex_1()
                .min_h_0()
                .mx(px(-6.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .overflow_y_scroll()
                .children(rows)
                .into_any_element()
        };

        div().flex_1().min_h_0().flex().flex_col().gap(px(4.0)).child(head).child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_a_clip_is() {
        for color in ["#0A84FF", " #fff ", "#ffff", "#0a84ff80", "rgb(10, 132, 255)", "RGBA(10 132 255 / 50%)", "hsl(210, 100%, 52%)"] {
            assert_eq!(kind_of(color), ClipKind::Color, "{color}");
        }
        for (text, kind) in [
            ("https://example.com/a?b=c", ClipKind::Url),
            ("HTTP://example.com", ClipKind::Url),
            ("hello@example.com", ClipKind::Email),
            ("+1 234,56", ClipKind::Number),
            ("-42", ClipKind::Number),
            ("fn main() {\n}", ClipKind::Code),
            ("hello", ClipKind::Text),
            ("#12345", ClipKind::Text),
            ("#ggg", ClipKind::Text),
            ("rgb()", ClipKind::Text),
            ("rgb(red)", ClipKind::Text),
            ("https://example.com and more", ClipKind::Text),
            ("https://", ClipKind::Text),
            ("a@b", ClipKind::Text),
            ("a@b.", ClipKind::Text),
            ("a@@b.c", ClipKind::Text),
            ("two\nlines", ClipKind::Text),
            ("+", ClipKind::Text),
            ("1 + 1", ClipKind::Text),
            ("", ClipKind::Text),
        ] {
            assert_eq!(kind_of(text), kind, "{text:?}");
        }
    }

    #[test]
    fn previews_a_clip_on_one_short_line() {
        assert_eq!(preview("  two\n\t lines  ", 80), "two lines");
        assert_eq!(preview("abcdef", 6), "abcdef");
        assert_eq!(preview("abcdefg", 6), "abcde…");
        assert_eq!(preview("ééééééé", 6), "ééééé…");
    }

    #[test]
    fn describes_an_image_by_its_size() {
        use ain_core::features::clipboard::Picture;
        let image =
            Clip { id: 1, text: String::new(), image: Some(Picture { width: 640, height: 480, thumb: String::new() }), copied_at: 0 };
        assert_eq!(describe(&image, 80), "Image · 640 × 480");
        let text = Clip { id: 2, text: "two\nlines".into(), image: None, copied_at: 0 };
        assert_eq!(describe(&text, 80), "two lines");
    }

    #[test]
    fn keeps_the_picture_of_each_image_clip_while_it_is_listed() {
        use ain_core::features::clipboard::Picture;
        let mut png = Vec::new();
        let picture = image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 0, 0, 255]));
        picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let url = format!("data:image/png;base64,{}", STANDARD.encode(&png));
        let clip = |id: u32, thumb: &str| Clip {
            id,
            text: String::new(),
            image: Some(Picture { width: 3, height: 2, thumb: thumb.to_string() }),
            copied_at: 0,
        };
        let text = Clip { id: 9, text: "hello".into(), image: None, copied_at: 0 };
        let mut thumbs = Thumbs::default();
        thumbs.follow(&[clip(1, &url), clip(2, "data:image/png;base64,!!"), text.clone()]);
        assert_eq!(thumbs.shown.keys().copied().collect::<Vec<_>>(), [1], "an unreadable picture falls back to the badge");
        // Blue first, as GPUI draws.
        assert_eq!(thumbs.shown[&1].as_bytes(0).map(|bytes| bytes[..4].to_vec()), Some(vec![0, 0, 255, 255]));
        let first = Arc::clone(&thumbs.shown[&1]);
        thumbs.follow(&[clip(1, &url), text.clone()]);
        assert!(Arc::ptr_eq(&first, &thumbs.shown[&1]), "read once");
        thumbs.follow(&[text]);
        assert!(thumbs.shown.is_empty() && thumbs.retired.len() == 1);
    }

    #[test]
    fn says_how_long_ago_a_clip_was_copied() {
        let said: Vec<String> = [0, 9_999, 42_000, 5 * 60_000, 2 * 3_600_000, 3 * 86_400_000].into_iter().map(ago).collect();
        assert_eq!(said, ["now", "now", "42s", "5m", "2h", "3d"]);
    }

    #[test]
    fn counts_the_clips_over_the_list() {
        assert_eq!(heading(2), "2 RECENT");
        assert_eq!(heading(0), "HISTORY");
    }

    #[test]
    fn reads_the_color_a_clip_names() {
        let rgba = |text: &str| color_of(text).map(Rgba::from).map(|c| [c.r, c.g, c.b, c.a].map(|n| (n * 255.0).round() as u32));
        assert_eq!(rgba("#0A84FF"), Some([10, 132, 255, 255]));
        assert_eq!(rgba("#0af"), Some([0, 170, 255, 255]));
        assert_eq!(rgba("#0a84ff80"), Some([10, 132, 255, 128]));
        assert_eq!(rgba("rgb(10, 132, 255)"), Some([10, 132, 255, 255]));
        assert_eq!(rgba("rgba(100% 0% 0% / 50%)"), Some([255, 0, 0, 128]));
        assert_eq!(rgba("hsl(0, 100%, 50%)"), Some([255, 0, 0, 255]));
        assert_eq!(rgba("hsl(120 100% 50% / 0.5)"), Some([0, 255, 0, 128]));
        assert_eq!(rgba("rgb(1, 2)"), None);
        assert_eq!(rgba("rgb(1.2.3, 2, 3)"), None);
        assert_eq!(rgba("hello"), None);
    }
}
