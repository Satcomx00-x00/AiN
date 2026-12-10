//! The settings window: a menu of sections on the left, the chosen one on the right. Each section
//! is a view of its own (one file each) that changes the settings through `app::save` and follows
//! them through the `Ain` global, so what is changed here shows on the island at once.

mod about;
mod appearance;
pub(crate) mod controls;
mod general;
mod layout;
mod notifications;
mod providers;
mod shortcuts;
mod widgets;

use ain_core::settings::{Navigate, valid_target};
use gpui_kit::{
    AnyView, AnyWindowHandle, App, AppContext, Bounds, Context, FontWeight, Global, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowOptions,
    component::{ActiveTheme, Theme, ThemeMode, h_flex, scroll::ScrollableElement, v_flex},
    div,
    prelude::FluentBuilder,
    px, size,
};

use crate::{
    app::Ain,
    ui,
    widget::{self, follow},
};

const TITLE: &str = "AiN settings";
const SIZE: (f32, f32) = (820.0, 600.0);
const MIN_SIZE: (f32, f32) = (640.0, 480.0);
const NAV_WIDTH: f32 = 208.0;
/// The notification history's widget id: listed under Notifications in the menu.
const HISTORY: &str = "notifications";

/// A page of the window's menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    General,
    Appearance,
    Layout,
    Notifications,
    Shortcuts,
    Widgets,
    Providers,
    About,
}

impl Section {
    /// In the menu's order.
    pub const ALL: [Self; 8] =
        [Self::General, Self::Appearance, Self::Layout, Self::Notifications, Self::Shortcuts, Self::Widgets, Self::Providers, Self::About];

    /// Its name in a target: what `open_settings` and `Navigate` take.
    pub fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Layout => "layout",
            Self::Notifications => "notifications",
            Self::Shortcuts => "shortcuts",
            Self::Widgets => "widgets",
            Self::Providers => "providers",
            Self::About => "about",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Layout => "Layout",
            Self::Notifications => "Notifications",
            Self::Shortcuts => "Shortcuts",
            Self::Widgets => "Widgets",
            Self::Providers => "AI providers",
            Self::About => "About",
        }
    }

    /// Inner markup of its 16×16 icon.
    pub fn icon(self) -> &'static str {
        match self {
            Self::General => r#"<path d="M3 4.5h10M3 11.5h10"/><circle cx="6" cy="4.5" r="1.75"/><circle cx="10.5" cy="11.5" r="1.75"/>"#,
            Self::Appearance => {
                r#"<path d="M8 1.75a6.25 6.25 0 1 0 0 12.5c.9 0 1.4-.6 1.4-1.3 0-.9-.8-1.2-.8-2 0-.7.6-1.2 1.3-1.2h1.5a2.85 2.85 0 0 0 2.85-2.85C14.25 4.1 11.45 1.75 8 1.75z"/><circle cx="4.9" cy="7.4" r=".9"/><circle cx="7.2" cy="4.7" r=".9"/><circle cx="10.4" cy="5.2" r=".9"/>"#
            }
            Self::Layout => r#"<rect x="2.5" y="3" width="11" height="10" rx="2"/><path d="M2.5 7h11M7 7v6"/>"#,
            Self::Notifications => {
                r#"<path d="M8 2.5a4 4 0 0 0-4 4V10l-1.25 1.75h10.5L12 10V6.5a4 4 0 0 0-4-4z"/><path d="M6.6 13.5a1.5 1.5 0 0 0 2.8 0"/>"#
            }
            Self::Shortcuts => {
                r#"<rect x="1.75" y="4" width="12.5" height="8" rx="1.75"/><path d="M4.5 6.75h.01M7 6.75h.01M9.5 6.75h.01M12 6.75h-.5M5 9.5h6"/>"#
            }
            Self::Widgets => {
                r#"<rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1"/><rect x="9" y="2.5" width="4.5" height="4.5" rx="1"/><rect x="2.5" y="9" width="4.5" height="4.5" rx="1"/><rect x="9" y="9" width="4.5" height="4.5" rx="1"/>"#
            }
            Self::Providers => r#"<path d="M8 1.75 13.5 4.9v6.2L8 14.25 2.5 11.1V4.9z"/><path d="M2.5 4.9 8 8l5.5-3.1M8 8v6.25"/>"#,
            Self::About => r#"<circle cx="8" cy="8" r="6"/><path d="M8 7.25v3.5M8 5.25v.01"/>"#,
        }
    }

    fn by_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.id() == id)
    }
}

/// Where the window is: a section, or one widget's page under Widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Section(Section),
    /// By the widget's id.
    Widget(&'static str),
}

impl Place {
    /// The section the menu marks.
    pub fn section(self) -> Section {
        match self {
            Self::Section(section) => section,
            Self::Widget(_) => Section::Widgets,
        }
    }
}

/// The place a target names: "layout" is that section, "widgets:clock" the clock's page. A
/// section that doesn't exist is nowhere; a widget that doesn't exist is the list of them all.
pub fn parse_target(target: &str) -> Option<Place> {
    if !valid_target(target) {
        return None;
    }
    let place = target.split_once('?').map_or(target, |(place, _)| place);
    let (section, card) = place.split_once(':').unwrap_or((place, ""));
    let section = Section::by_id(section)?;
    let widget = (section == Section::Widgets).then(|| widget::by_id(card)).flatten();
    Some(widget.map_or(Place::Section(section), |meta| Place::Widget(meta.id)))
}

/// The settings window, while there is one.
#[derive(Default)]
enum Open {
    #[default]
    Closed,
    /// Asked for; the system hasn't shown it yet.
    Opening,
    Shown {
        window: AnyWindowHandle,
        view: WeakEntity<Settings>,
    },
}

impl Global for Open {}

/// Opens the settings window at `target` (its first page when `None`, or when the target names
/// no place). There is one window: when it is already open, it comes forward and goes there.
/// Checks for a newer version now: what the tray's "Check for Updates…" does, after showing About.
pub fn check_for_updates(cx: &mut App) {
    about::About::check(cx);
}

pub fn open(cx: &mut App, target: Option<&str>) {
    let place = target.and_then(parse_target);
    let shown = match cx.default_global::<Open>() {
        Open::Opening => return,
        Open::Shown { view, .. } => view.upgrade().is_some(),
        Open::Closed => false,
    };
    if shown {
        return show(cx, place);
    }
    cx.set_global(Open::Opening);
    paint(cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(SIZE.0), px(SIZE.1)), cx))),
        window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
        titlebar: Some(TitlebarOptions { title: Some(TITLE.into()), ..TitlebarOptions::default() }),
        ..WindowOptions::default()
    };
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        let view = cx.new(|cx| Settings::new(place.unwrap_or(Place::Section(Section::General)), window, cx));
        cx.set_global(Open::Shown { window: window.window_handle(), view: view.downgrade() });
        window.activate_window();
        view
    });
    cx.spawn(async move |cx| {
        if let Err(e) = opened.await {
            eprintln!("ain: couldn't open the settings window: {e}");
            cx.update(|cx| cx.set_global(Open::Closed));
        }
    })
    .detach();
}

/// Takes the open window to `target`, if it names a place. Safe to call from inside the window:
/// it moves once what is running now is done.
pub fn go(cx: &mut App, target: &str) {
    if let Some(place) = parse_target(target) {
        show(cx, Some(place));
    }
}

/// Brings the open window forward, at `place` when given.
fn show(cx: &mut App, place: Option<Place>) {
    let Some(Open::Shown { window, view }) = cx.try_global::<Open>() else { return };
    let (window, view) = (*window, view.clone());
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, cx| {
            if let Some(place) = place {
                let _ = view.update(cx, |settings, cx| settings.show(place, window, cx));
            }
            window.activate_window();
        });
    });
}

/// Gives the component library the island's look: dark, with the accent color of the settings.
fn paint(cx: &mut App) {
    if !cx.theme().mode.is_dark() {
        Theme::change(ThemeMode::Dark, None, cx);
    }
    let palette = cx.global::<Ain>().palette;
    let (accent, on_accent) = (ui::color(palette.accent), ui::color(palette.on_accent));
    if cx.theme().primary == accent && cx.theme().primary_foreground == on_accent {
        return;
    }
    let (hover, active) = (ui::mix(0xffffff, palette.accent, 0.12), ui::mix(0x000000, palette.accent, 0.12));
    Theme::update(cx, |theme| {
        let colors = &mut theme.colors;
        (colors.primary, colors.primary_hover, colors.primary_active, colors.primary_foreground) = (accent, hover, active, on_accent);
        (colors.button_primary, colors.button_primary_hover, colors.button_primary_active) = (accent, hover, active);
        colors.button_primary_foreground = on_accent;
        (colors.ring, colors.link, colors.link_hover, colors.link_active) = (accent, accent, hover, active);
        (colors.slider_bar, colors.slider_thumb, colors.caret) = (accent, ui::color(0xffffff), accent);
        colors.selection = ui::faded(palette.accent, 0.35);
    });
}

/// The window's view: the menu, and the page of the place it is at.
pub struct Settings {
    place: Place,
    page: AnyView,
}

impl Settings {
    fn new(place: Place, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The accent color is the island's: it follows the settings here too.
        cx.observe_global::<Ain>(|_, cx| {
            paint(cx);
            cx.notify();
        })
        .detach();
        follow(cx, |_, Navigate(target): Navigate, cx| go(cx, &target));
        Self { place, page: page_of(place, window, cx) }
    }

    fn show(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        if place != self.place {
            self.place = place;
            self.page = page_of(place, window, cx);
            cx.notify();
        }
    }

    fn menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (foreground, muted, lit, hover) = (theme.foreground, theme.muted_foreground, theme.secondary, theme.secondary.opacity(0.5));
        let at = self.place.section();
        let brand = h_flex()
            .items_center()
            .gap_2()
            .px_2()
            .pb_3()
            .child(
                div()
                    .w(px(30.0))
                    .h(px(11.0))
                    .rounded_b(px(6.0))
                    .bg(ui::color(cx.global::<Ain>().palette.bg))
                    .border_1()
                    .border_color(theme.border),
            )
            .child(div().font_weight(FontWeight::BOLD).child("AiN"))
            .child(div().text_sm().text_color(muted).child("Settings"));
        v_flex()
            .w(px(NAV_WIDTH))
            .flex_none()
            .h_full()
            .p_3()
            .gap_0p5()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(brand)
            .children(Section::ALL.into_iter().flat_map(|section| {
                // The history is a widget, but it's looked for under the notifications' settings: their child in the menu.
                let history = widget::by_id(HISTORY).filter(|_| section == Section::Notifications);
                let on_history = self.place == Place::Widget(HISTORY);
                let item = |id: &'static str, icon: &'static str, label: &'static str, current: bool, place: Place| {
                    h_flex()
                        .id(id)
                        .items_center()
                        .gap_2p5()
                        .px_2p5()
                        .py_1p5()
                        .rounded(px(8.0))
                        .text_sm()
                        .cursor_pointer()
                        .text_color(if current { foreground } else { muted })
                        .when(current, |item| item.bg(lit).font_weight(FontWeight::MEDIUM))
                        .when(!current, |item| item.hover(move |item| item.bg(hover)))
                        .on_click(cx.listener(move |settings, _, window, cx| settings.show(place, window, cx)))
                        .child(ui::icon(icon).size(px(16.0)).text_color(if current { foreground } else { muted }))
                        .child(label)
                };
                let current = section == at && !(on_history && section == Section::Widgets);
                let child = history.map(|meta| item("history", meta.icon, meta.label, on_history, Place::Widget(meta.id)).ml_4());
                [Some(item(section.id(), section.icon(), section.label(), current, Place::Section(section))), child].into_iter().flatten()
            }))
    }
}

/// Builds the page of a place.
fn page_of(place: Place, window: &mut Window, cx: &mut App) -> AnyView {
    match place {
        Place::Section(Section::General) => cx.new(|cx| general::General::new(window, cx)).into(),
        Place::Section(Section::Appearance) => cx.new(|cx| appearance::Appearance::new(window, cx)).into(),
        Place::Section(Section::Layout) => cx.new(layout::Layout::new).into(),
        Place::Section(Section::Notifications) => cx.new(|cx| notifications::Notifications::new(window, cx)).into(),
        Place::Section(Section::Shortcuts) => cx.new(shortcuts::Shortcuts::new).into(),
        Place::Section(Section::Widgets) => cx.new(widgets::List::new).into(),
        Place::Section(Section::Providers) => cx.new(|cx| providers::Providers::new(window, cx)).into(),
        Place::Section(Section::About) => cx.new(about::About::new).into(),
        Place::Widget(id) => match widget::by_id(id) {
            Some(meta) => cx.new(|cx| widgets::Page::new(meta, window, cx)).into(),
            None => cx.new(widgets::List::new).into(),
        },
    }
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A page keeps its own scroll position: each place scrolls from its top.
        let scroll_id = match self.place {
            Place::Section(section) => SharedString::from(section.id()),
            Place::Widget(id) => SharedString::from(format!("widgets:{id}")),
        };
        let theme = cx.theme();
        h_flex().size_full().items_start().bg(theme.background).text_color(theme.foreground).child(self.menu(cx)).child(
            div().flex_1().min_w_0().h_full().child(
                div()
                    .size_full()
                    .overflow_y_scrollbar()
                    .id(scroll_id)
                    .child(div().max_w(px(760.0)).mx_auto().px_6().py_6().child(self.page.clone())),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_names_a_section_or_a_widgets_page() {
        for section in Section::ALL {
            assert_eq!(parse_target(section.id()), Some(Place::Section(section)), "{}", section.id());
        }
        assert_eq!(parse_target("widgets:clock"), Some(Place::Widget("clock")));
        assert_eq!(parse_target("widgets:clock").map(Place::section), Some(Section::Widgets));
    }

    #[test]
    fn a_target_that_names_no_place_is_nowhere() {
        for bad in ["", "nowhere", "General", "widgets/../x", "plugins", "page:notes?id=3", "widgets:<script>"] {
            assert_eq!(parse_target(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_unknown_card_is_its_section() {
        assert_eq!(parse_target("widgets:gone"), Some(Place::Section(Section::Widgets)));
        assert_eq!(parse_target("widgets:"), Some(Place::Section(Section::Widgets)));
        assert_eq!(parse_target("about:updates"), Some(Place::Section(Section::About)));
        assert_eq!(parse_target("layout?from=island"), Some(Place::Section(Section::Layout)));
    }
}
