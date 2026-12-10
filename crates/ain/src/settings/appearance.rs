//! Settings → Appearance: the pill's shape and colors, and what it plays when AiN starts.

use ain_core::settings::play_greeting;
use gpui_kit::{
    App, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled,
    Subscription, Window,
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div, px,
};

use super::controls::{Choice, Edit, Number, Picker, TextBox, color_field, group, page, row, segmented, wide_row};
use crate::{
    app::{self, Ain},
    config::{CURVE_RANGE, General, HIDDEN_STYLE, PillSize, REVEAL_RANGE, WIDTH_RANGE},
    theme::{THEMES, Theme, parse_hex, theme_by_id, typed_hex},
    ui,
};

/// The built-in pill styles, the default first: id, name, what it looks like.
pub const STYLES: &[(&str, &str, &str)] = &[
    ("pill", "Pill", "A glance at each end."),
    ("solo", "Solo", "One glance in the middle: an alert, music, or the right spot."),
    ("stub", "Stub", "A small tab with one mark: music bars, a ring, a dot."),
    ("sliver", "Sliver", "A thin strip without text: progress, alerts and the mic in color."),
    (HIDDEN_STYLE, "Hidden", "The Pill, shown only when the cursor rests on its spot."),
];

const SIZES: &[(&str, &str)] = &[("low", "Low profile"), ("normal", "Normal"), ("large", "Large")];

/// What the startup animation's setting holds for none.
const NO_GREETING: &str = "none";
/// The startup animations, the default first, then none at all.
pub const GREETINGS: &[(&str, &str)] =
    &[("hello", "Hello"), ("boing", "Boing"), ("sparkle", "Sparkle"), ("typewriter", "Typewriter"), (NO_GREETING, "None")];

const PLAY: &str = r#"<path d="M5 3.5v9l7.5-4.5z"/>"#;

/// The startup animation to show as chosen: one that no longer exists plays the default.
pub fn greeting_shown(stored: &str) -> &'static str {
    GREETINGS.iter().find(|(id, _)| *id == stored).map_or(GREETINGS[0].0, |(id, _)| id)
}

/// Choosing a theme takes its pill and accent colors too.
fn pick_theme(cx: &mut App, theme: &'static Theme) {
    app::save(cx, |s| {
        s.general.theme = theme.id.into();
        s.general.pill_color = theme.bg.into();
        s.general.accent_color = theme.accent.into();
    });
}

/// Every theme as a tile in its own colors, the chosen one ringed.
fn theme_grid(chosen: &str, cx: &App) -> Div {
    let (ring, muted, foreground, border) = (cx.theme().primary, cx.theme().muted_foreground, cx.theme().foreground, cx.theme().border);
    let color = |hex: &str| parse_hex(hex).map_or(border, ui::color);
    h_flex().flex_wrap().gap_3().children(THEMES.iter().map(|theme| {
        let current = theme.id == chosen;
        let dots = [theme.accent, theme.ok, theme.warn, theme.hot].map(|hex| div().size(px(8.0)).rounded_full().bg(color(hex)));
        let preview = h_flex()
            .items_center()
            .justify_between()
            .h(px(46.0))
            .px_2p5()
            .rounded(px(10.0))
            .bg(color(theme.bg))
            .border_2()
            .border_color(if current { ring } else { border })
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(color(theme.fg)).child("Aa"))
            .child(h_flex().gap_0p5().children(dots));
        v_flex()
            .id(theme.id)
            .w(px(104.0))
            .gap_1p5()
            .cursor_pointer()
            .on_click(move |_, _, cx| pick_theme(cx, theme))
            .child(preview)
            .child(div().text_xs().truncate().text_color(if current { foreground } else { muted }).child(theme.name))
    }))
}

pub struct Appearance {
    style: Picker,
    reveal: Number,
    width: Number,
    curve: Number,
    pill_color: TextBox,
    accent_color: TextBox,
    greeting: Picker,
    _settings: Subscription,
}

/// One of the two colors the user sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tint {
    Pill,
    Accent,
}

impl Tint {
    fn of(self, general: &mut General) -> &mut String {
        match self {
            Self::Pill => &mut general.pill_color,
            Self::Accent => &mut general.accent_color,
        }
    }
}

/// A color's box: saves the color as it is typed, once it reads as one; left unreadable, the box
/// shows the saved color again.
fn color_box(tint: Tint, general: &General, window: &mut Window, cx: &mut Context<Appearance>) -> TextBox {
    let value = tint.of(&mut general.clone()).clone();
    TextBox::line(&value, "#rrggbb", false, window, cx, move |appearance, edit, text, window, cx| match typed_hex(text) {
        Some(color) => app::save(cx, |s| *tint.of(&mut s.general) = color),
        None if edit == Edit::Done => {
            let saved = tint.of(&mut cx.global::<Ain>().settings.general.clone()).clone();
            let field = if tint == Tint::Pill { &appearance.pill_color } else { &appearance.accent_color };
            field.set(&saved, window, cx);
        }
        None => {}
    })
}

impl Appearance {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let general = cx.global::<Ain>().settings.general.clone();
        let styles = STYLES.iter().map(|&(id, label, _)| Choice::new(id, label)).collect();
        let greetings = GREETINGS.iter().map(|&(id, label)| Choice::new(id, label)).collect();
        let settings = cx.observe_global_in::<Ain>(window, |appearance, window, cx| {
            appearance.sync(window, cx);
            cx.notify();
        });
        Self {
            style: Picker::new(styles, &general.style, false, window, cx, |id, cx| {
                let id = id.to_string();
                app::save(cx, |s| s.general.style = id);
            }),
            reveal: Number::in_range(REVEAL_RANGE, general.reveal_delay, cx, |ms, cx| app::save(cx, |s| s.general.reveal_delay = ms)),
            width: Number::in_range(WIDTH_RANGE, general.pill_width, cx, |px, cx| app::save(cx, |s| s.general.pill_width = px)),
            curve: Number::in_range(CURVE_RANGE, general.pill_curve, cx, |percent, cx| app::save(cx, |s| s.general.pill_curve = percent)),
            pill_color: color_box(Tint::Pill, &general, window, cx),
            accent_color: color_box(Tint::Accent, &general, window, cx),
            greeting: Picker::new(greetings, greeting_shown(&general.greeting), false, window, cx, |id, cx| {
                let id = id.to_string();
                app::save(cx, |s| s.general.greeting = id);
            }),
            _settings: settings,
        }
    }

    fn sync(&self, window: &mut Window, cx: &mut App) {
        let general = cx.global::<Ain>().settings.general.clone();
        self.style.sync(&general.style, window, cx);
        self.reveal.sync(general.reveal_delay as f32, window, cx);
        self.width.sync(general.pill_width as f32, window, cx);
        self.curve.sync(general.pill_curve as f32, window, cx);
        self.pill_color.sync(&general.pill_color, window, cx);
        self.accent_color.sync(&general.accent_color, window, cx);
        self.greeting.sync(greeting_shown(&general.greeting), window, cx);
    }
}

impl Render for Appearance {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let general = cx.global::<Ain>().settings.general.clone();
        let theme = theme_by_id(&general.theme);
        let hidden = general.style == HIDDEN_STYLE;
        let style_hint = STYLES.iter().find(|(id, ..)| *id == general.style).map_or("", |(.., description)| description);
        let size = segmented("size", SIZES, general.pill_size.id(), cx, |_, id, _, cx| {
            if let Some(size) = PillSize::ALL.into_iter().find(|size| size.id() == id) {
                app::save(cx, |s| s.general.pill_size = size);
            }
        });

        let mut pill = vec![
            row("Pill style", style_hint, self.style.render(180.0), cx),
            row("Size", "A hardware notch keeps its own size.", size, cx),
        ];
        if hidden {
            pill.push(row("Show after", "How long the cursor must rest there.", self.reveal.render("ms", cx), cx));
        }
        pill.push(row("Pill width", "At the Normal size.", self.width.render("px", cx), cx));
        pill.push(row("Corner curve", "From square corners to a full pill.", self.curve.render("%", cx), cx));

        let pill_color = color_field("pill-color", &self.pill_color, &general.pill_color, theme.bg, cx, move |_, cx| {
            app::save(cx, |s| s.general.pill_color = theme.bg.into());
        });
        let accent_color = color_field("accent-color", &self.accent_color, &general.accent_color, theme.accent, cx, move |_, cx| {
            app::save(cx, |s| s.general.accent_color = theme.accent.into());
        });

        let chosen = greeting_shown(&general.greeting);
        let foreground = cx.theme().foreground;
        let play = Button::new("play-greeting")
            .small()
            .ghost()
            .tooltip("Play it on the island")
            .disabled(chosen == NO_GREETING)
            .child(ui::icon(PLAY).text_color(foreground))
            .on_click(move |_, _, cx| {
                let core = cx.global::<Ain>().services.core.clone();
                if let Err(e) = play_greeting(&core, chosen.to_string()) {
                    eprintln!("ain: couldn't play the startup animation: {e}");
                }
            });

        page("Appearance", "The pill's shape and colors, and what it plays when AiN starts.", cx)
            .child(group(Some("Pill"), pill, cx))
            .child(group(
                Some("Colors"),
                vec![
                    wide_row("Theme", theme.name, theme_grid(theme.id, cx), cx),
                    row("Pill color", "The island's background.", pill_color, cx),
                    row("Accent color", "Buttons, progress and highlights, here too.", accent_color, cx),
                ],
                cx,
            ))
            .child(group(
                Some("Startup"),
                vec![row(
                    "Startup animation",
                    "Played on the island each time AiN starts.",
                    h_flex().items_center().gap_2().child(self.greeting.render(150.0)).child(play),
                    cx,
                )],
                cx,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::is_id;

    #[test]
    fn styles_and_animations_have_ids_the_settings_keep() {
        for (id, label, description) in STYLES {
            assert!(is_id(id) && !label.is_empty() && !description.is_empty(), "{id}");
        }
        for (id, label) in GREETINGS {
            assert!(is_id(id) && ain_core::settings::valid_greeting(id) && !label.is_empty(), "{id}");
        }
        assert_eq!(STYLES[0].0, General::default().style);
        assert_eq!(GREETINGS[0].0, General::default().greeting);
    }

    #[test]
    fn every_theme_draws_as_a_tile_in_its_own_colors() {
        for theme in THEMES {
            for hex in [theme.bg, theme.fg, theme.accent, theme.ok, theme.warn, theme.hot] {
                assert!(parse_hex(hex).is_some(), "{}: {hex}", theme.id);
            }
            assert!(!theme.name.is_empty() && theme_by_id(theme.id).id == theme.id);
        }
    }

    #[test]
    fn an_unknown_animation_shows_as_the_default() {
        assert_eq!(greeting_shown("sparkle"), "sparkle");
        assert_eq!(greeting_shown("none"), "none");
        assert_eq!(greeting_shown("one-that-is-gone"), "hello");
    }
}
