//! The settings window: a menu of sections on the left, the chosen one on the right. Each section
//! is a view of its own (one file each) that changes the settings through `app::save` and follows
//! them through the `Ain` global, so what is changed here shows on the island at once.

mod about;
mod appearance;
pub(crate) mod controls;
mod general;
mod notifications;
mod pill;
mod providers;
mod search;
mod shortcuts;
mod widgets;

use std::time::Duration;

use ain_core::settings::{Navigate, valid_target};
use gpui_kit::{
    AnyElement, AnyView, AnyWindowHandle, App, AppContext, Bounds, Context, DragMoveEvent, Entity, FocusHandle, Focusable, FontWeight,
    Global, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement,
    Styled, Subscription, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowOptions,
    component::{
        ActiveTheme, Sizable, Theme, ThemeMode, h_flex,
        input::{Input, InputEvent, InputState},
        kbd::Kbd,
        scroll::ScrollableElement,
        v_flex,
    },
    div, point,
    prelude::FluentBuilder,
    px, size,
};

use self::controls::Sought;
use crate::{
    app::Ain,
    ui,
    widget::{self, CATALOGUE, Meta, follow},
};

const TITLE: &str = "AiN settings";
const SIZE: (f32, f32) = (820.0, 600.0);
const MIN_SIZE: (f32, f32) = (640.0, 480.0);
const NAV_WIDTH: f32 = 216.0;
/// How long a note stays.
const NOTE: Duration = Duration::from_secs(4);
/// How near the top or bottom of the page a drag scrolls it, and how fast at the very edge (px a move).
const EDGE: f32 = 48.0;
const SPEED: f32 = 14.0;
/// Frames a search result's row is waited for before giving up on bringing it into view.
const SEEK_FRAMES: u8 = 6;

const GRID: &str = r#"<rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1"/><rect x="9" y="2.5" width="4.5" height="4.5" rx="1"/><rect x="2.5" y="9" width="4.5" height="4.5" rx="1"/><rect x="9" y="9" width="4.5" height="4.5" rx="1"/>"#;
const SEARCH: &str = r#"<circle cx="7" cy="7" r="4.25"/><path d="M10.25 10.25 13.5 13.5"/>"#;
const CHEVRON: &str = r#"<path d="M6.5 4 10.5 8l-4 4"/>"#;
/// The notification history's widget id: listed under Notifications in the menu.
const HISTORY: &str = "notifications";

/// A page of the window's menu. The pill's page keeps the id it had as "Layout": targets saved or sent by
/// other versions still lead there.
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
    /// In the menu's order: the island's own settings, the widgets, what they connect to, then About at the foot.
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
            Self::Layout => "Pill",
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
            Self::Layout => r#"<path d="M2.5 4.5h11v1.5a3 3 0 0 1-3 3h-5a3 3 0 0 1-3-3z"/><path d="M4.5 12h7"/>"#,
            Self::Notifications => {
                r#"<path d="M8 2.5a4 4 0 0 0-4 4V10l-1.25 1.75h10.5L12 10V6.5a4 4 0 0 0-4-4z"/><path d="M6.6 13.5a1.5 1.5 0 0 0 2.8 0"/>"#
            }
            Self::Shortcuts => {
                r#"<rect x="1.75" y="4" width="12.5" height="8" rx="1.75"/><path d="M4.5 6.75h.01M7 6.75h.01M9.5 6.75h.01M12 6.75h-.5M5 9.5h6"/>"#
            }
            Self::Widgets => GRID,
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

/// For looking at a page without the pointer (see `AIN_TRY_COMMAND`): the place named by
/// `AIN_TRY_SETTINGS`, e.g. "notifications" or "widgets:clock", opens in the settings window two
/// seconds after the app starts.
pub fn try_at_start(cx: &mut App) {
    let Some(target) = std::env::var("AIN_TRY_SETTINGS").ok().filter(|target| !target.is_empty()) else { return };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(2)).await;
        cx.update(|cx| open(cx, Some(&target)));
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

/// Says something short in the open window, for a few seconds: what a change just did.
pub fn note(cx: &mut App, text: impl Into<SharedString>) {
    let Some(Open::Shown { view, .. }) = cx.try_global::<Open>() else { return };
    let (view, text) = (view.clone(), text.into());
    cx.defer(move |cx| _ = view.update(cx, |settings, cx| settings.say(text, cx)));
}

/// How far to scroll with the pointer at `y`: toward the edge it's near, faster nearer it.
pub fn edge_speed(y: f32, top: f32, bottom: f32) -> f32 {
    let into = if y < top + EDGE {
        y - top - EDGE
    } else if y > bottom - EDGE {
        y - bottom + EDGE
    } else {
        0.0
    };
    (into.clamp(-EDGE, EDGE) / EDGE * SPEED).round()
}

/// One line of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Section(Section),
    /// "All widgets": the list of them.
    AllWidgets,
    /// A widget's page; `child` under the section above it rather than among the widgets.
    Widget {
        id: &'static str,
        child: bool,
    },
    /// A title over the items that follow.
    Group(&'static str),
}

impl Item {
    /// Where it leads; nowhere for a title.
    pub fn place(self) -> Option<Place> {
        match self {
            Self::Section(section) => Some(Place::Section(section)),
            Self::AllWidgets => Some(Place::Section(Section::Widgets)),
            Self::Widget { id, .. } => Some(Place::Widget(id)),
            Self::Group(_) => None,
        }
    }
}

/// The menu, top to bottom; About sits apart, at its foot.
pub fn menu(widgets: &'static [Meta]) -> Vec<Item> {
    let section = |section| Item::Section(section);
    // The history is a widget, but it's looked for under the notifications' settings: their child in the menu.
    let history = widgets.iter().filter(|meta| meta.id == HISTORY).map(|meta| Item::Widget { id: meta.id, child: true });
    let others = widgets.iter().filter(|meta| meta.id != HISTORY).map(|meta| Item::Widget { id: meta.id, child: false });
    [section(Section::General), section(Section::Appearance), section(Section::Layout), section(Section::Notifications)]
        .into_iter()
        .chain(history)
        .chain([section(Section::Shortcuts), Item::Group("Widgets"), Item::AllWidgets])
        .chain(others)
        .chain([Item::Group("Integrations"), section(Section::Providers)])
        .collect()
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

/// The window's view: the menu with its search box, and the page of the place it is at, or what
/// the search found.
pub struct Settings {
    place: Place,
    page: AnyView,
    search: Entity<InputState>,
    /// What's typed in the search box; while it isn't empty, the results take the page.
    query: String,
    /// Everything search can find.
    entries: Vec<search::Entry>,
    /// The result the keyboard is on.
    picked: usize,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// A short note, and which one it is: a newer one isn't taken away by the older one's timer.
    note: Option<SharedString>,
    noted: usize,
    /// Frames left to find the row a search result led to.
    seeking: u8,
    _search: Subscription,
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
        cx.set_global(Sought::default());
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search settings"));
        let typed = cx.subscribe_in(&search, window, |settings, search, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                settings.query = search.read(cx).value().to_string();
                settings.picked = 0;
                settings.scroll.set_offset(point(px(0.0), px(0.0)));
                cx.notify();
            }
            InputEvent::PressEnter { .. } => settings.open_result(settings.picked, window, cx),
            _ => {}
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            place,
            page: page_of(place, window, cx),
            search,
            query: String::new(),
            entries: search::entries(CATALOGUE),
            picked: 0,
            scroll: ScrollHandle::new(),
            focus,
            note: None,
            noted: 0,
            seeking: 0,
            _search: typed,
        }
    }

    /// Goes to `place`, leaving the search and whatever row it had lit.
    fn show(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        self.seek(None, window, cx);
        self.clear_search(window, cx);
        self.go_to(place, window, cx);
    }

    fn go_to(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        if place != self.place {
            self.place = place;
            self.page = page_of(place, window, cx);
        }
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.query.is_empty() || !self.search.read(cx).value().is_empty() {
            self.query.clear();
            self.search.update(cx, |search, cx| search.set_value("", window, cx));
        }
        self.picked = 0;
    }

    fn say(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.noted += 1;
        self.note = Some(text);
        cx.notify();
        let noted = self.noted;
        cx.spawn(async move |settings, cx| {
            cx.background_executor().timer(NOTE).await;
            _ = settings.update(cx, |settings, cx| {
                if settings.noted == noted {
                    settings.note = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Lights the row called `field` on the page shown, and brings it into view once it is drawn.
    fn seek(&mut self, field: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.seeking = if field.is_some() { SEEK_FRAMES } else { 0 };
        cx.set_global(Sought { label: field.map(SharedString::from), ..Sought::default() });
        if self.seeking > 0 {
            cx.on_next_frame(window, Self::reveal);
        }
    }

    /// Scrolls the sought row to the middle of the page, once it was drawn.
    fn reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.seeking == 0 {
            return;
        }
        let Some(row) = cx.global::<Sought>().seen.get() else {
            self.seeking -= 1;
            if self.seeking > 0 {
                cx.notify();
                cx.on_next_frame(window, Self::reveal);
            }
            return;
        };
        self.seeking = 0;
        let (view, offset) = (self.scroll.bounds(), self.scroll.offset());
        let centered = offset.y - (row.origin.y - view.origin.y) + (view.size.height - row.size.height) / 2.0;
        let lowest = -self.scroll.max_offset().y;
        self.scroll.set_offset(point(offset.x, centered.clamp(lowest.min(px(0.0)), px(0.0))));
        cx.notify();
    }

    fn found(&self) -> Vec<&search::Entry> {
        search::search(&self.query, &self.entries)
    }

    /// Opens the result at `at`: its page, with its row lit.
    fn open_result(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((target, field)) = self.found().get(at).map(|entry| (entry.target.clone(), entry.field.clone())) else { return };
        let Some(place) = parse_target(&target) else { return };
        self.clear_search(window, cx);
        self.go_to(place, window, cx);
        self.seek(field, window, cx);
        self.focus.focus(window, cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let searching = self.search.read(cx).focus_handle(cx).is_focused(window);
        match keys.key.as_str() {
            "f" | "k" if keys.modifiers.control && !keys.modifiers.alt => {
                let search = self.search.read(cx).focus_handle(cx);
                search.focus(window, cx);
                cx.stop_propagation();
            }
            "escape" if searching && !self.query.is_empty() => {
                self.clear_search(window, cx);
                cx.notify();
                cx.stop_propagation();
            }
            "down" if searching => {
                self.picked = (self.picked + 1).min(self.found().len().saturating_sub(1));
                cx.notify();
            }
            "up" if searching => {
                self.picked = self.picked.saturating_sub(1);
                cx.notify();
            }
            _ => {}
        }
    }

    /// Scrolls the page while something is dragged near its top or bottom, so a list reaches the
    /// pill in a short window.
    fn drag_scroll(&mut self, event: &DragMoveEvent<pill::Dragged>, _: &mut Window, cx: &mut Context<Self>) {
        let view = event.bounds;
        let by = edge_speed(f32::from(event.event.position.y), f32::from(view.origin.y), f32::from(view.origin.y + view.size.height));
        if by == 0.0 {
            return;
        }
        let offset = self.scroll.offset();
        let lowest = (-self.scroll.max_offset().y).min(px(0.0));
        self.scroll.set_offset(point(offset.x, (offset.y - px(by)).clamp(lowest, px(0.0))));
        cx.notify();
    }

    fn item(&self, item: Item, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (foreground, muted, lit, hover) = (theme.foreground, theme.muted_foreground, theme.secondary, theme.secondary.opacity(0.5));
        let (id, icon, label, indent): (SharedString, &'static str, &'static str, bool) = match item {
            Item::Group(title) => {
                return div()
                    .px_2p5()
                    .pt_3()
                    .pb_1()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(muted)
                    .child(title)
                    .into_any_element();
            }
            Item::Section(section) => (section.id().into(), section.icon(), section.label(), false),
            Item::AllWidgets => ("all-widgets".into(), GRID, "All widgets", false),
            Item::Widget { id, .. } => {
                let Some(meta) = widget::by_id(id) else { return div().into_any_element() };
                (format!("widget-{id}").into(), meta.icon, meta.label, true)
            }
        };
        let Some(place) = item.place() else { return div().into_any_element() };
        // While results show, the menu marks no place.
        let current = self.query.trim().is_empty() && place == self.place;
        h_flex()
            .id(id)
            .items_center()
            .gap_2p5()
            .px_2p5()
            .py_1p5()
            .rounded(px(8.0))
            .text_sm()
            .cursor_pointer()
            .when(indent, |item| item.ml_4())
            .text_color(if current { foreground } else { muted })
            .when(current, |item| item.bg(lit).font_weight(FontWeight::MEDIUM))
            .when(!current, |item| item.hover(move |item| item.bg(hover)))
            .on_click(cx.listener(move |settings, _, window, cx| settings.show(place, window, cx)))
            .child(ui::icon(icon).size(px(16.0)).text_color(if current { foreground } else { muted }))
            .child(div().min_w_0().truncate().child(label))
            .into_any_element()
    }

    fn menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, border, sidebar) = (theme.muted_foreground, theme.border, theme.sidebar);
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
                    .border_color(border),
            )
            .child(div().font_weight(FontWeight::BOLD).child("AiN"))
            .child(div().text_sm().text_color(muted).child("Settings"));
        let search = Input::new(&self.search)
            .small()
            .cleanable(true)
            .prefix(ui::icon(SEARCH).text_color(muted))
            .suffix(h_flex().gap_0p5().child(Kbd::label("Ctrl")).child(Kbd::label("F")));
        let items: Vec<AnyElement> = menu(CATALOGUE).into_iter().map(|item| self.item(item, cx)).collect();
        v_flex()
            .w(px(NAV_WIDTH))
            .flex_none()
            .h_full()
            .p_3()
            .gap_2()
            .bg(sidebar)
            .border_r_1()
            .border_color(border)
            .child(brand)
            .child(search)
            .child(div().flex_1().min_h_0().child(v_flex().id("nav-list").size_full().gap_0p5().overflow_y_scrollbar().children(items)))
            .child(div().pt_2().border_t_1().border_color(border).child(self.item(Item::Section(Section::About), cx)))
    }

    /// What the search found, each result leading to its setting.
    fn results(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (border, muted, lit, hover) = (theme.border, theme.muted_foreground, theme.secondary, theme.secondary.opacity(0.6));
        let found = self.found();
        let rows: Vec<_> = found
            .iter()
            .enumerate()
            .map(|(at, entry)| {
                h_flex()
                    .id(("result", at))
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_2p5()
                    .cursor_pointer()
                    .when(at > 0, |row| row.border_t_1().border_color(border))
                    .when(at == self.picked, |row| row.bg(lit))
                    .when(at != self.picked, |row| row.hover(move |row| row.bg(hover)))
                    .on_click(cx.listener(move |settings, _, window, cx| settings.open_result(at, window, cx)))
                    .child(controls::caption(entry.label.clone(), entry.hint.clone(), cx))
                    .child(div().flex_none().text_xs().text_color(muted).child(entry.place.clone()))
                    .child(ui::icon(CHEVRON).text_color(muted))
            })
            .collect();
        let page = controls::page("Search", search::lead(rows.len(), &self.query), cx);
        if rows.is_empty() { page } else { page.child(controls::card(cx).children(rows)) }.into_any_element()
    }
}

/// Builds the page of a place.
fn page_of(place: Place, window: &mut Window, cx: &mut App) -> AnyView {
    match place {
        Place::Section(Section::General) => cx.new(|cx| general::General::new(window, cx)).into(),
        Place::Section(Section::Appearance) => cx.new(|cx| appearance::Appearance::new(window, cx)).into(),
        Place::Section(Section::Layout) => cx.new(|cx| pill::Pill::new(window, cx)).into(),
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
        let searching = !self.query.trim().is_empty();
        let shown = if searching { self.results(cx) } else { self.page.clone().into_any_element() };
        let theme = cx.theme();
        let (background, foreground, border, popover) = (theme.background, theme.foreground, theme.border, theme.popover);
        let note =
            self.note.clone().map(|text| {
                h_flex().absolute().bottom_4().left_0().right_0().justify_center().child(
                    div().px_3().py_2().rounded(px(10.0)).border_1().border_color(border).bg(popover).text_sm().shadow_md().child(text),
                )
            });
        h_flex()
            .size_full()
            .items_start()
            .bg(background)
            .text_color(foreground)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(self.menu(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .relative()
                    .on_drag_move(cx.listener(Self::drag_scroll))
                    .child(
                        div()
                            .id("page")
                            .size_full()
                            .track_scroll(&self.scroll)
                            .overflow_y_scroll()
                            .child(div().max_w(px(760.0)).mx_auto().px_6().py_6().child(shown)),
                    )
                    .vertical_scrollbar(&self.scroll)
                    .children(note),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_lists_the_islands_settings_then_the_widgets_then_what_they_connect_to() {
        let items = menu(CATALOGUE);
        let sections: Vec<Section> =
            items.iter().filter_map(|item| if let Item::Section(section) = item { Some(*section) } else { None }).collect();
        assert_eq!(
            sections,
            [Section::General, Section::Appearance, Section::Layout, Section::Notifications, Section::Shortcuts, Section::Providers]
        );
        // The history sits right under Notifications, and nowhere else.
        let notifications = items.iter().position(|item| *item == Item::Section(Section::Notifications)).unwrap();
        assert_eq!(items[notifications + 1], Item::Widget { id: HISTORY, child: true });
        assert_eq!(items[notifications + 2], Item::Section(Section::Shortcuts));
        assert_eq!(items.iter().filter(|item| matches!(item, Item::Widget { id, .. } if *id == HISTORY)).count(), 1);
        // Every other widget, in the catalogue's order, under "All widgets".
        let all = items.iter().position(|item| *item == Item::AllWidgets).unwrap();
        assert_eq!(items[all - 1], Item::Group("Widgets"));
        let listed: Vec<&str> =
            items[all + 1..].iter().map_while(|item| if let Item::Widget { id, child: false } = item { Some(*id) } else { None }).collect();
        let others: Vec<&str> = CATALOGUE.iter().map(|meta| meta.id).filter(|id| *id != HISTORY).collect();
        assert_eq!(listed, others);
        assert_eq!(items[items.len() - 2..], [Item::Group("Integrations"), Item::Section(Section::Providers)]);
    }

    #[test]
    fn every_menu_item_leads_somewhere_but_the_titles() {
        for item in menu(CATALOGUE) {
            assert_eq!(item.place().is_none(), matches!(item, Item::Group(_)), "{item:?}");
        }
        assert_eq!(Item::AllWidgets.place(), Some(Place::Section(Section::Widgets)));
        assert_eq!(Item::Widget { id: "clock", child: false }.place(), parse_target("widgets:clock"));
    }

    #[test]
    fn the_pills_page_keeps_the_layouts_address() {
        assert_eq!((Section::Layout.id(), Section::Layout.label()), ("layout", "Pill"));
        assert_eq!(parse_target("layout"), Some(Place::Section(Section::Layout)));
    }

    #[test]
    fn a_drag_scrolls_toward_the_edge_the_pointer_is_near_faster_nearer_it() {
        assert_eq!(
            [edge_speed(400.0, 0.0, 800.0), edge_speed(0.0, 0.0, 800.0), edge_speed(24.0, 0.0, 800.0), edge_speed(-50.0, 0.0, 800.0)],
            [0.0, -14.0, -7.0, -14.0]
        );
        assert_eq!([edge_speed(800.0, 0.0, 800.0), edge_speed(776.0, 0.0, 800.0), edge_speed(900.0, 0.0, 800.0)], [14.0, 7.0, 14.0]);
    }

    #[test]
    fn a_target_names_a_section_or_a_widgets_page() {
        for section in Section::ALL {
            assert_eq!(parse_target(section.id()), Some(Place::Section(section)), "{}", section.id());
        }
        assert_eq!(parse_target("widgets:clock"), Some(Place::Widget("clock")));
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
