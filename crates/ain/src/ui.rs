//! What the island's views are drawn with: its colors, and the few elements every widget shares.

use std::time::Duration;

use gpui_kit::{
    AnyView, App, AppContext, BoxShadow, Context, Div, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Render,
    Rgba, SharedString, Stateful, Styled, Svg, Window, div, hsla, point, prelude::FluentBuilder, px, relative, rgb, svg,
};

use crate::{app::Ain, theme::Palette};

/// A palette color (0xRRGGBB) as GPUI takes it.
pub fn color(rgb_value: u32) -> Hsla {
    rgb(rgb_value).into()
}

/// `over` at `amount` (0–1) on `base`: an opaque blend of the two.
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

/// The island's colors, ready to draw with. Everything derives from the palette's background,
/// text and accent, as the settings give them.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub palette: Palette,
    pub fg: Hsla,
    /// Secondary text.
    pub muted: Hsla,
    /// The faintest fill: a quiet button, the tab bar.
    pub faint: Hsla,
    /// The empty part of a bar or a ring; a button at rest.
    pub track: Hsla,
    /// A quiet button under the pointer.
    pub hover: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    /// Text on an accent background.
    pub on_accent: Hsla,
    pub ok: Hsla,
    pub warn: Hsla,
    pub hot: Hsla,
    pub done: Hsla,
}

impl Look {
    pub fn new(palette: Palette) -> Self {
        Self {
            palette,
            fg: color(palette.fg),
            muted: mix(palette.fg, palette.bg, 0.55),
            faint: faded(palette.fg, 0.06),
            track: faded(palette.fg, 0.10),
            hover: faded(palette.fg, 0.16),
            accent: color(palette.accent),
            accent_soft: faded(palette.accent, 0.20),
            on_accent: color(palette.on_accent),
            ok: color(palette.ok),
            warn: color(palette.warn),
            hot: color(palette.hot),
            done: color(palette.done),
        }
    }

    /// The colors the settings give right now.
    pub fn of(cx: &App) -> Self {
        Self::new(cx.global::<Ain>().palette)
    }
}

/// A 16×16 stroke icon from its inner SVG markup, 14 px. It takes no color from what is around it:
/// give it one with `.text_color(..)`, or it draws nothing.
/// The markup is the icon's identity: the same constant always draws the same cached image.
pub fn icon(markup: &'static str) -> Svg {
    svg().path(SharedString::from(format!("{INLINE}{markup}"))).size(px(14.0)).flex_none()
}

/// Asset paths starting with this carry an icon's markup rather than name a file.
pub const INLINE: &str = "inline:";

/// The SVG document around an icon's inner markup.
pub fn icon_document(markup: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
        markup.replace("currentColor", "black")
    )
}

/// A button as the panels draw them: a rounded chip. Give it content, an `on_click`, and its
/// look under the pointer with `.hover(..)` (`look.hover` is the usual fill): GPUI takes one
/// hover style per element, so the caller sets it.
pub fn button(id: impl Into<ElementId>, look: &Look) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(10.0))
        .bg(look.track)
        .cursor_pointer()
}

/// A round button, `size` across: transport controls, the timer's start.
pub fn round_button(id: impl Into<ElementId>, size: f32, look: &Look) -> Stateful<Div> {
    button(id, look).size(px(size)).p(px(0.0)).rounded_full()
}

/// A small uppercase label over or beside a value.
pub fn eyebrow(label: impl Into<SharedString>, look: &Look) -> Div {
    div().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(look.muted).child(label.into())
}

/// A bar filled to `part` (0–1) in `fill`, `height` px tall.
pub fn bar(part: f32, height: f32, fill: Hsla, look: &Look) -> impl IntoElement {
    div()
        .h(px(height))
        .rounded(px(height / 2.0))
        .bg(look.track)
        .overflow_hidden()
        .child(div().h_full().w(relative(part.clamp(0.0, 1.0))).rounded(px(height / 2.0)).bg(fill))
}

/// How long the pointer rests on something before its hint shows: a little under GPUI's half second.
pub const TIP_DELAY: Duration = Duration::from_millis(350);

/// What the pointer finds when it rests on something: what it is, what more there is to know, and
/// what pressing it does. Drawn like the island, not like the system's tooltip: its colors and its
/// corners, a bold line over lighter ones, the keys as keycaps.
#[derive(Debug, Clone, Default)]
pub struct Tip {
    title: SharedString,
    detail: Option<SharedString>,
    footer: Option<SharedString>,
    action: Option<SharedString>,
    keys: Vec<SharedString>,
}

impl Tip {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), ..Self::default() }
    }

    /// More about it, under the title, in a lighter color and wrapped.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into()).filter(|detail: &SharedString| !detail.is_empty());
        self
    }

    /// Where it comes from or when, in small type at the foot.
    pub fn footer(mut self, footer: impl Into<SharedString>) -> Self {
        self.footer = Some(footer.into());
        self
    }

    /// What pressing it does, in the accent color.
    pub fn action(mut self, action: impl Into<SharedString>) -> Self {
        self.action = Some(action.into());
        self
    }

    /// A key that does the same, shown at the end of the title.
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.keys.push(key.into());
        self
    }

    /// What `.tooltip(..)` takes. Use it with `.tooltip_show_delay(TIP_DELAY)`.
    pub fn build(self) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| cx.new(|_| self.clone()).into()
    }
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let keycaps = self.keys.iter().map(|key| {
            div()
                .flex_none()
                .min_w(px(18.0))
                .h(px(18.0))
                .px(px(5.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.0))
                .border_1()
                .border_color(faded(look.palette.fg, 0.24))
                .text_size(px(10.5))
                .text_color(look.muted)
                .child(key.clone())
        });
        // A long detail wraps at a fixed width: left to the widest it may be, the text is measured
        // before it wraps and its last line is drawn over what follows.
        let wide = self.detail.as_ref().is_some_and(|detail| detail.chars().count() > 34);
        div()
            .when(wide, |tip| tip.w(px(272.0)))
            .max_w(px(280.0))
            .px(px(11.0))
            .py(px(8.0))
            .flex()
            .flex_col()
            .gap(px(3.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(faded(look.palette.fg, 0.16))
            .bg(color(look.palette.bg))
            .shadow(vec![BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.5),
                offset: point(px(0.0), px(6.0)),
                blur_radius: px(18.0),
                spread_radius: px(-4.0),
                inset: false,
            }])
            .font_family(".SystemUIFont")
            .text_size(px(12.5))
            .line_height(px(17.0))
            .text_color(look.fg)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).child(self.title.clone()))
                    .children(keycaps),
            )
            .children(self.detail.clone().map(|detail| div().text_size(px(12.0)).text_color(look.muted).child(detail)))
            .children(self.footer.clone().map(|footer| div().text_size(px(11.0)).text_color(look.muted.opacity(0.8)).child(footer)))
            .children(
                self.action.clone().map(|action| {
                    div().mt(px(2.0)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(look.accent).child(action)
                }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tip_says_only_what_it_was_given() {
        let tip = Tip::new("Dismiss").detail("").footer("Discord · 2m ago").key("Del");
        assert_eq!(tip.title.as_ref(), "Dismiss");
        assert!(tip.detail.is_none(), "an empty detail is no detail");
        assert_eq!((tip.footer.as_deref(), tip.keys.len(), tip.action.is_none()), (Some("Discord · 2m ago"), 1, true));
    }

    #[test]
    fn mixes_two_colors_channel_by_channel() {
        let half: Rgba = mix(0xffffff, 0x000000, 0.5).into();
        assert!((half.r - 0.5).abs() < 0.01 && (half.g - 0.5).abs() < 0.01 && (half.b - 0.5).abs() < 0.01);
        assert_eq!(faded(0xff0000, 0.25).a, 0.25);
    }

    #[test]
    fn an_icon_draws_in_one_color_whatever_its_markup_says() {
        let document = icon_document(r#"<path d="M1 1" fill="currentColor" stroke="none"/>"#);
        assert!(document.starts_with("<svg ") && document.ends_with("</svg>"));
        assert!(document.contains(r#"fill="black""#) && !document.contains("currentColor"));
    }
}
