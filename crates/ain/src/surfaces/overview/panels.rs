//! The overview's bar, its two columns of panels and what each panel holds. Every panel is the
//! same frame (an icon, a name, a state in words) around a body of a height known in advance,
//! which is what lets a panel glide open and shut: its slot in the column follows a spring.

use std::sync::Arc;

use ain_core::features::{media::Control, transcript::Phase as Hearing};
use gpui_kit::{
    AnimationExt, AnyElement, App, Bounds, Context, DispatchPhase, Div, ElementId, FocusHandle, FontWeight, HitboxBehavior,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Role,
    SharedString, SpringAnimation, Stateful, StatefulInteractiveElement, Styled, Window, canvas, div, fill, img, point,
    prelude::FluentBuilder, px, relative, size,
};
use jiff::Zoned;

use super::{
    Host, Then,
    model::{self, Mood, Panel, Side},
    motion::{self, Arrival},
};
use crate::{
    app::Ain,
    draw,
    island::wings::{month, month_away},
    locale::{Locale, local, time_of},
    shortcuts,
    ui::{self, Look, color, faded},
    widgets::{
        clipboard::{ago, describe, mark},
        media::{self, NEXT, NOTE, PAUSE, PLAY, PREVIOUS},
        timer::{self, State as Countdown},
        volume::{self, MUTED, SPEAKER, THUMB, TRACK},
    },
};

const SEARCH: &str = r#"<circle cx="7" cy="7" r="4.5"/><path d="M10.5 10.5L14 14"/>"#;
const CHEV_LEFT: &str = r#"<path d="M10 3.5L5.5 8l4.5 4.5"/>"#;
const CHEV_RIGHT: &str = r#"<path d="M6 3.5L10.5 8 6 12.5"/>"#;
const CLOSE: &str = r#"<path d="M4 4l8 8M12 4l-8 8"/>"#;
const HISTORY: &str = r#"<path d="M3.25 8a4.75 4.75 0 1 0 1.4-3.36M3.25 2.75v2.5h2.5M8 5.5V8l1.75 1.25"/>"#;
const QUIET: &str = r#"<circle cx="8" cy="8" r="5.5"/>"#;
const WORKING: &str = r#"<path d="M13.5 8A5.5 5.5 0 1 1 8 2.5"/>"#;
const ASKING: &str = r#"<path d="M8 2.25 14.25 13H1.75z"/><path d="M8 6.5v3M8 11.25v.01"/>"#;
const WRONG: &str = r#"<circle cx="8" cy="8" r="5.5"/><path d="M5.75 5.75l4.5 4.5M10.25 5.75l-4.5 4.5"/>"#;

/// The bar's buttons and the panels' own, tall.
const BUTTON: f32 = 32.0;
/// A source of the volume panel: its name above its slider.
const SOURCE: f32 = 40.0;
const SOURCE_GAP: f32 = 8.0;
/// The most sources the volume panel shows.
const MOST_SOURCES: usize = 3;

/// A text button of the panels: a rounded chip. `primary` fills it with the accent, the one thing
/// the panel wants done. It is reached with the keyboard while the panels are live, and says so
/// with a ring when it is.
pub(super) fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    focus: Option<FocusHandle>,
    look: &Look,
) -> Stateful<Div> {
    let label = label.into();
    let (fill, hover) = if primary { (look.accent, look.accent.opacity(0.85)) } else { (look.track, look.hover) };
    let ring = look.fg;
    let button = div()
        .id(id)
        .h(px(BUTTON))
        .px(px(12.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(9.0))
        .border_2()
        .border_color(gpui_kit::transparent_black())
        .bg(fill)
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if primary { look.on_accent } else { look.fg })
        .hover(move |button| button.bg(hover))
        .focus_visible(move |style| style.border_color(ring))
        .cursor_pointer()
        .role(Role::Button)
        .aria_label(label.clone())
        .child(label);
    reachable(button, focus)
}

/// A text button that can't be used for now: quiet, and the pointer says so. Whoever clicks it
/// does nothing; the one who made it has to ignore the click too.
pub(super) fn disabled_button(id: impl Into<ElementId>, label: impl Into<SharedString>, look: &Look) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .h(px(BUTTON))
        .px(px(12.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(9.0))
        .border_2()
        .border_color(gpui_kit::transparent_black())
        .bg(look.faint)
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(look.muted)
        .cursor_default()
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_description("Not available yet")
        .child(label)
}

/// A round button with an icon alone, `side` across: its `label` is what a screen reader says
/// and what shows when the pointer rests on it.
pub(super) fn icon_button(
    id: impl Into<ElementId>,
    markup: &'static str,
    label: impl Into<SharedString>,
    side: f32,
    quiet: bool,
    focus: Option<FocusHandle>,
    look: &Look,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let (hover, ring) = (look.hover, look.fg);
    let tip = label.clone();
    let button = div()
        .id(id)
        .size(px(side))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_2()
        .border_color(gpui_kit::transparent_black())
        .when(!quiet, |button| button.bg(look.track))
        .hover(move |button| button.bg(hover))
        .focus_visible(move |style| style.border_color(ring))
        .cursor_pointer()
        .role(Role::Button)
        .aria_label(label)
        .tooltip_show_delay(ui::TIP_DELAY)
        .tooltip(ui::Tip::new(tip).build())
        .child(ui::icon(markup).size(px(16.0)).text_color(look.fg));
    reachable(button, focus)
}

/// Makes a control reachable with the keyboard, when it has a handle to be reached by: Tab stops
/// on it (the handle says so itself, as an explicit one does), and the ring of `focus_visible`
/// shows on it (which only a control with a handle of its own can show). Without a handle, the
/// panels are not live: nothing stops there.
pub(super) fn reachable<E: StatefulInteractiveElement>(element: E, focus: Option<FocusHandle>) -> E {
    match focus {
        Some(handle) => element.track_focus(&handle),
        None => element,
    }
}

/// The focus handles of the controls of a window, each made the first time it is asked for and
/// kept under the control's name, since a handle that is made again on every frame is never the one in focus.
#[derive(Default)]
pub struct Handles(std::collections::HashMap<String, FocusHandle>);

impl Handles {
    /// The handle for `key`, if the controls are live: with none, nothing can be tabbed to.
    pub fn get(&mut self, key: &str, live: bool, cx: &mut App) -> Option<FocusHandle> {
        live.then(|| self.0.entry(key.to_string()).or_insert_with(|| cx.focus_handle().tab_stop(true)).clone())
    }
}

/// A slim bar filled to `part` (0–1); the fill glides to each new value.
fn meter(id: impl Into<ElementId>, part: f32, fill_color: gpui_kit::Hsla, look: &Look) -> impl IntoElement {
    let id = id.into();
    div().h(px(4.0)).flex_1().rounded_full().bg(look.track).overflow_hidden().child(
        div().h_full().rounded_full().bg(fill_color).with_spring(
            id,
            SpringAnimation::new(motion::GLIDE).to(part).from(part),
            |fill, value| fill.w(relative(value.clamp(0.0, 1.0))),
        ),
    )
}

/// The panel's header: its icon, its name, and its state in words at the end.
fn header(panel: Panel, state: Option<SharedString>, action: Option<AnyElement>, look: &Look) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .h(px(model::HEADER))
        .text_color(look.muted)
        .child(ui::icon(panel.icon()).size(px(16.0)).text_color(look.muted))
        .child(div().flex_1().min_w_0().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(look.fg).child(panel.label()))
        .children(state.map(|state| div().flex_none().text_size(px(12.0)).child(state)))
        .children(action)
}

fn plain(text: impl Into<SharedString>, look: &Look) -> AnyElement {
    div().h(px(model::EMPTY_BODY)).flex().items_center().text_size(px(12.0)).text_color(look.muted).child(text.into()).into_any_element()
}

/// What a panel's body comes to: how tall it is, what its header says at the end, and the body.
struct Body {
    height: f32,
    state: Option<SharedString>,
    /// A button at the end of the header.
    action: Option<AnyElement>,
    content: AnyElement,
}

impl Host {
    /// The bar: the time, a button for each panel to show or hide it, the search, and the way out.
    pub(super) fn bar(
        &mut self,
        look: &Look,
        hidden: &[String],
        live: bool,
        arrival: Arrival,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let at = local(self.data.now);
        let (locale, twelve) = (Locale::system(), cx.global::<Ain>().settings.text("clock", "format").unwrap_or("auto").to_string());
        // The chat is the first of them: shown or hidden like a panel, and where it has no room, the agent's window.
        let chat_shown = model::is_shown(hidden, model::CHAT_ID) && self.chat_fits(window);
        let chat = icon_button(
            "show:chat",
            Panel::Agent.icon(),
            if chat_shown { "Hide the agent chat" } else { "Open the agent chat" },
            BUTTON,
            true,
            self.handles.get("show:chat", live, cx),
            look,
        )
        .aria_keyshortcuts("C")
        .when(chat_shown, |button| button.bg(look.track))
        .aria_toggled(if chat_shown { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
        .on_click(cx.listener(|host, _, window, cx| host.toggle_chat(window, cx)));
        let toggles: Vec<_> = Panel::ALL
            .into_iter()
            .map(|panel| {
                let shown = model::shown(hidden, panel);
                let label = format!("{} {}", if shown { "Hide" } else { "Show" }, panel.label().to_lowercase());
                let focus = self.handles.get(&format!("show:{}", panel.id()), live, cx);
                icon_button(named("show", panel.id()), panel.icon(), label, BUTTON, true, focus, look)
                    .when(shown, |button| button.bg(look.track))
                    .aria_toggled(if shown { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
                    .on_click(cx.listener(move |host, _, _, cx| host.toggle_panel(panel, cx)))
            })
            .collect();
        let search = div()
            .id("search")
            .w(px(220.0))
            .h(px(BUTTON))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded(px(9.0))
            .border_2()
            .border_color(gpui_kit::transparent_black())
            .bg(look.faint)
            .hover({
                let hover = look.track;
                move |search| search.bg(hover)
            })
            .focus_visible({
                let ring = look.fg;
                move |style| style.border_color(ring)
            })
            .cursor_pointer()
            .text_color(look.muted)
            .role(Role::Button)
            .aria_label("Search")
            .aria_keyshortcuts("/")
            .child(ui::icon(SEARCH).size(px(15.0)).text_color(look.muted))
            .child(div().flex_1().child("Search"))
            .child(key("/", look))
            .on_click(cx.listener(|host, _, window, cx| host.leave(Then::Palette, window, cx)));
        let search = reachable(search, self.handles.get("search", live, cx));
        let close = icon_button("close", CLOSE, "Close the overview", BUTTON, true, self.handles.get("close", live, cx), look)
            .aria_keyshortcuts("Escape")
            .on_click(cx.listener(|host, _, window, cx| host.leave(Then::Nothing, window, cx)));
        let bar = div()
            .id("bar")
            .occlude()
            .h(px(super::BAR_HEIGHT))
            .px(px(14.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(faded(look.palette.fg, 0.10))
            .bg(color(look.palette.bg))
            .role(Role::Toolbar)
            .aria_label("Overview")
            .child(clock(&at, locale, &twelve, look))
            .child(divider(look))
            .child(chat)
            .children(toggles)
            .child(divider(look))
            .child(search)
            .child(close);
        let bar = motion::present(bar, "bar", arrival.target, arrival.config, (0.0, -16.0));
        div().absolute().top(px(super::BAR_TOP)).left_0().right_0().flex().justify_center().child(bar)
    }

    /// One column of panels, the shown ones and those still folding away.
    #[allow(clippy::too_many_arguments, reason = "everything a column draws with comes from the one render")]
    pub(super) fn column(
        &mut self,
        side: Side,
        hidden: &[String],
        look: &Look,
        live: bool,
        stage: usize,
        closing: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mounted = self.mounted;
        let heard = model::heard_present(&self.data.hearing, &self.data.heard);
        let update = self.update_view(cx).is_some();
        // The rows are counted among the panels on show: one that isn't there takes no turn of the arrival.
        let panels: Vec<AnyElement> = model::column(side)
            .filter(|panel| mounted[index_of(*panel)] && (*panel != Panel::Heard || heard) && (*panel != Panel::Update || update))
            .enumerate()
            .map(|(row, panel)| self.panel(panel, row, model::shown(hidden, panel), look, live, stage, closing, cx))
            .collect();
        let column = div()
            .id(match side {
                Side::Left => "left",
                Side::Right => "right",
            })
            .absolute()
            .top(px(super::COLUMNS_TOP))
            .w(px(super::COLUMN))
            .max_h(super::column_height(window))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .children(panels);
        match side {
            Side::Left => column.left(px(super::MARGIN)),
            Side::Right => column.right(px(super::MARGIN)),
        }
    }

    /// A panel in its slot of the column: the slot glides to the panel's height (or to nothing
    /// when it is hidden) and the panel arrives in it, a row after the one above.
    #[allow(clippy::too_many_arguments, reason = "everything a panel draws with comes from the one render")]
    fn panel(
        &mut self,
        panel: Panel,
        row: usize,
        shown: bool,
        look: &Look,
        live: bool,
        stage: usize,
        closing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Body { height, state, action, content } = match panel {
            Panel::Update => self.update(live, look, cx),
            Panel::Music => self.music(live, look, cx),
            Panel::Volume => self.volume(live, look, cx),
            Panel::Clipboard => self.clipboard(live, look, cx),
            Panel::Quick => self.quick(live, look, cx),
            Panel::Today => self.today(live, look, cx),
            Panel::Heard => self.heard(live, look, cx),
            Panel::Notifications => self.notifications(live, look, cx),
            Panel::Agent => self.agent(live, look, cx),
            Panel::Timer => self.timer(live, look, cx),
            Panel::Machine => self.machine(look),
            Panel::Privacy => self.privacy(look),
        };
        let natural = model::framed(height);
        let target = if shown && !closing { 1.0 } else { 0.0 };
        let arrival = if closing { 0.0 } else { motion::arrived(stage, motion::turn_of_panel(row)) };
        let card = div()
            .id(named("card", panel.id()))
            .occlude()
            .w_full()
            .h(px(natural))
            .flex()
            .flex_col()
            .gap(px(model::INSET))
            .pt(px(model::PAD_TOP))
            .pb(px(model::PAD_BOTTOM))
            .px(px(16.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(faded(look.palette.fg, 0.10))
            .bg(color(look.palette.bg))
            .role(Role::Group)
            .aria_label(panel.label())
            .child(header(panel, state, action, look))
            .child(content);
        let card = motion::present(
            card,
            ElementId::Name(format!("panel:{}", panel.id()).into()),
            arrival * target,
            if closing { motion::LEAVE } else { motion::ARRIVE },
            (0.0, 14.0),
        );
        // A panel in the first moments is already as tall as it will be; one the user brings back later unfolds.
        let first = if self.stage < motion::STAGES { natural + model::GAP } else { 0.0 };
        let slot = if shown { natural + model::GAP } else { 0.0 };
        div()
            .w_full()
            .flex_none()
            .overflow_hidden()
            .pb(px(model::GAP))
            .child(card)
            .with_spring(
                ElementId::Name(format!("slot:{}", panel.id()).into()),
                SpringAnimation::new(motion::GLIDE).to(slot).from(first),
                |slot, height| slot.h(px(height.max(0.0))),
            )
            .into_any_element()
    }

    fn music(&mut self, live: bool, look: &Look, cx: &mut Context<Self>) -> Body {
        let Some(track) = self.data.track.clone() else {
            return Body { height: model::EMPTY_BODY, state: None, action: None, content: plain("Nothing is playing", look) };
        };
        let accent = self.data.cover.as_ref().and_then(|cover| cover.ambient).map_or(look.accent, color);
        let at = media::position(&track, self.data.now);
        let part = if track.duration_ms > 0 { at as f32 / track.duration_ms as f32 } else { 0.0 };
        let total = if track.duration_ms > 0 { media::elapsed(track.duration_ms) } else { String::new() };
        let by = [track.artist.as_str(), track.app.as_str()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
        let cover = div().size(px(56.0)).flex_none().flex().items_center().justify_center().rounded(px(10.0)).bg(look.track);
        let cover = match &mut self.data.cover {
            Some(shown) => {
                shown.drawn = true;
                cover.child(img(shown.image.clone()).size(px(56.0)).rounded(px(10.0)))
            }
            None => cover.child(ui::icon(NOTE).size(px(22.0)).text_color(look.muted)),
        };
        let heading = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(div().truncate().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(track.title.clone())))
            .child(div().truncate().text_size(px(12.0)).text_color(look.muted).child(SharedString::from(by)));
        let time = |text: String| div().w(px(36.0)).flex_none().text_size(px(11.0)).text_color(look.muted).child(SharedString::from(text));
        let progress = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(14.0))
            .child(time(media::elapsed(at)))
            .child(meter("music-progress", part, accent, look))
            .child(time(total).text_right());
        let toggle = div()
            .id("play")
            .size(px(40.0))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_2()
            .border_color(gpui_kit::transparent_black())
            .bg(look.fg)
            .hover({
                let fg = look.fg;
                move |button| button.bg(fg.opacity(0.85))
            })
            .focus_visible({
                let ring = accent;
                move |style| style.border_color(ring)
            })
            .cursor_pointer()
            .role(Role::Button)
            .aria_label(if track.playing { "Pause" } else { "Play" })
            .aria_keyshortcuts("Space")
            .child(ui::icon(if track.playing { PAUSE } else { PLAY }).size(px(18.0)).text_color(color(look.palette.bg)))
            .on_click(cx.listener(|host, _, _, cx| host.act_media(Control::Toggle, cx)));
        let toggle = reachable(toggle, self.handles.get("play", live, cx));
        let controls = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(14.0))
            .h(px(40.0))
            .child(
                icon_button("previous", PREVIOUS, "Previous track", BUTTON, true, self.handles.get("previous", live, cx), look)
                    .on_click(cx.listener(|host, _, _, cx| host.act_media(Control::Previous, cx))),
            )
            .child(toggle)
            .child(
                icon_button("next", NEXT, "Next track", BUTTON, true, self.handles.get("next", live, cx), look)
                    .on_click(cx.listener(|host, _, _, cx| host.act_media(Control::Next, cx))),
            );
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(div().flex().items_center().gap(px(12.0)).child(cover).child(heading))
            .child(progress)
            .child(controls);
        let state = if track.playing { "playing" } else { "paused" };
        Body { height: 56.0 + 12.0 + 14.0 + 12.0 + 40.0, state: Some(state.into()), action: None, content: body.into_any_element() }
    }

    fn volume(&mut self, live: bool, look: &Look, cx: &mut Context<Self>) -> Body {
        let pinned = volume::pinned(cx);
        let shown: Vec<_> = volume::shown(&self.data.sources, &pinned).into_iter().take(MOST_SOURCES).cloned().collect();
        // No source to list (no pinned ones, no default device found): the output alone, if there is one.
        let rows: Vec<(Option<String>, String, f32, bool)> = if shown.is_empty() {
            self.data.output.iter().map(|output| (None, output.device.clone(), output.level, output.muted)).collect()
        } else {
            shown
                .iter()
                .map(|source| (Some(source.id.clone()), volume::short_name(&source.name).to_string(), source.level, source.muted))
                .collect()
        };
        if rows.is_empty() {
            return Body { height: model::EMPTY_BODY, state: None, action: None, content: plain("No audio output found", look) };
        }
        let count = rows.len();
        let held = self.data.held.clone();
        let sources: Vec<_> = rows
            .into_iter()
            .enumerate()
            .map(|(index, (source, name, level, muted))| {
                let level = held.as_ref().filter(|(held, _)| *held == source).map_or(level, |(_, level)| *level);
                self.source(index, source, name, level, muted, live, look, cx)
            })
            .collect();
        let body = div().flex().flex_col().gap(px(SOURCE_GAP)).children(sources);
        Body { height: model::stacked(count, SOURCE, SOURCE_GAP), state: None, action: None, content: body.into_any_element() }
    }

    /// One source: its mute button, its name and level over its slider.
    #[allow(clippy::too_many_arguments, reason = "a source is all of this, and nothing else shares it")]
    fn source(
        &mut self,
        index: usize,
        source: Option<String>,
        name: String,
        level: f32,
        muted: bool,
        live: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let toggle = source.clone();
        let mute = icon_button(
            ("mute", index),
            if muted { MUTED } else { SPEAKER },
            format!("{} {name}", if muted { "Unmute" } else { "Mute" }),
            BUTTON,
            true,
            self.handles.get(&format!("mute:{index}"), live, cx),
            look,
        )
        .on_click(cx.listener(move |host, _, _, cx| host.set_muted(toggle.clone(), !muted, cx)));
        let value = if muted { "off".to_string() } else { format!("{}", model::percent(level)) };
        let slider =
            slider(("level", index), source, level, muted, name.clone(), self.handles.get(&format!("level:{index}"), live, cx), look, cx);
        div()
            .h(px(SOURCE))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(mute)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .text_size(px(12.0))
                            .child(div().flex_1().min_w_0().truncate().text_color(look.muted).child(SharedString::from(name)))
                            .child(div().flex_none().child(SharedString::from(value))),
                    )
                    .child(slider),
            )
            .into_any_element()
    }

    fn clipboard(&mut self, live: bool, look: &Look, cx: &mut Context<Self>) -> Body {
        if self.data.clips.is_empty() {
            return Body { height: model::EMPTY_BODY, state: None, action: None, content: plain("Nothing copied yet", look) };
        }
        let now = self.data.now;
        let rows: Vec<AnyElement> = self
            .data
            .clips
            .iter()
            .take(model::MOST_ROWS)
            .enumerate()
            .map(|(index, clip)| {
                let (id, text) = (clip.id, SharedString::from(describe(clip, 80)));
                let row = div()
                    .id(("clip", index))
                    .h(px(model::ROW))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(9.0))
                    .border_2()
                    .border_color(gpui_kit::transparent_black())
                    .hover({
                        let hover = look.track;
                        move |row| row.bg(hover)
                    })
                    .focus_visible({
                        let ring = look.fg;
                        move |style| style.border_color(ring)
                    })
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(format!("Paste: {text}"))
                    .child(mark(clip, &self.thumbs, look))
                    .child(div().flex_1().min_w_0().truncate().child(text))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.0))
                            .text_color(look.muted)
                            .child(SharedString::from(ago(now.saturating_sub(clip.copied_at)))),
                    )
                    .on_click(cx.listener(move |host, _, window, cx| host.leave(Then::Paste(id), window, cx)));
                reachable(row, self.handles.get(&format!("clip:{index}"), live, cx)).into_any_element()
            })
            .collect();
        let more = div()
            .id("history")
            .h(px(model::ROW))
            .px(px(10.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .rounded(px(9.0))
            .border_2()
            .border_color(gpui_kit::transparent_black())
            .text_color(look.muted)
            .hover({
                let (hover, fg) = (look.track, look.fg);
                move |row| row.bg(hover).text_color(fg)
            })
            .focus_visible({
                let ring = look.fg;
                move |style| style.border_color(ring)
            })
            .cursor_pointer()
            .role(Role::Button)
            .aria_label("Show the whole clipboard history")
            .aria_keyshortcuts("H")
            .child(ui::icon(HISTORY).size(px(16.0)).text_color(look.muted))
            .child(div().flex_1().child("All the history"))
            .child(key("H", look))
            .on_click(cx.listener(|host, _, window, cx| host.open_history(window, cx)));
        let more = reachable(more, self.handles.get("history", live, cx));
        let count = rows.len();
        let body = div().flex().flex_col().children(rows).child(more);
        Body { height: (count + 1) as f32 * model::ROW, state: None, action: None, content: body.into_any_element() }
    }

    fn agent(&mut self, live: bool, look: &Look, cx: &mut Context<Self>) -> Body {
        let (name, line, mood) = model::agent_line(&self.data.agent);
        let (icon, tint) = match mood {
            Mood::Quiet => (QUIET, look.muted),
            Mood::Working => (WORKING, look.accent),
            Mood::Asking => (ASKING, look.warn),
            Mood::Wrong => (WRONG, look.hot),
        };
        let status = div()
            .h(px(40.0))
            .flex()
            .items_start()
            .gap(px(10.0))
            .child(div().pt(px(2.0)).child(ui::icon(icon).size(px(18.0)).text_color(tint)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(name)))
                    .child(div().line_clamp(1).text_size(px(12.0)).text_color(look.muted).child(SharedString::from(line))),
            );
        // With the chat on the screen, what there is to do is done there: the panel only says how things stand.
        let chat = self.chat_visible;
        let action = match &self.data.agent.phase {
            _ if chat => None,
            ain_core::features::cockpit::Phase::Asking { .. } => Some({
                button("agent-review", "Review the request", true, self.handles.get("agent-review", live, cx), look)
                    .on_click(cx.listener(|host, _, window, cx| host.review_request(window, cx)))
            }),
            ain_core::features::cockpit::Phase::Starting | ain_core::features::cockpit::Phase::Thinking => Some({
                button("agent-stop", "Stop", false, self.handles.get("agent-stop", live, cx), look).on_click(cx.listener(|_, _, _, cx| {
                    let _ = cx.global::<Ain>().services.cockpit.cancel();
                }))
            }),
            _ => Some(
                button("agent-ask", "Ask the agent", false, self.handles.get("agent-ask", live, cx), look)
                    .aria_keyshortcuts("C")
                    .on_click(cx.listener(|host, _, window, cx| host.ask_agent(window, cx))),
            ),
        };
        let height = if action.is_some() { 40.0 + 12.0 + BUTTON } else { 40.0 };
        let body = div().flex().flex_col().gap(px(12.0)).child(status).children(action.map(|action| div().flex().child(action)));
        Body { height, state: None, action: None, content: body.into_any_element() }
    }

    /// The countdown as a focus session: a ring with the time in it, the buttons beside it, and the
    /// two things a session does while it runs.
    fn timer(&mut self, live: bool, look: &Look, cx: &mut Context<Self>) -> Body {
        let now = self.data.now;
        let state = timer::settle(self.clock.read(cx).state(), now);
        let (fill_color, main) = match state {
            Countdown::Running { .. } => (look.accent, "Pause"),
            Countdown::Paused { .. } => (look.muted, "Resume"),
            Countdown::Done { .. } => (look.done, "Dismiss"),
            Countdown::Idle { .. } => (look.accent, "Start"),
        };
        let time = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(16.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(SharedString::from(timer::time_text(state, now)));
        // The ring is also the way to a countdown of any length: a click asks for one.
        let ring = div()
            .id("focus-ring")
            .relative()
            .size(px(model::FOCUS_RING))
            .flex_none()
            .rounded_full()
            .border_2()
            .border_color(gpui_kit::transparent_black())
            .focus_visible({
                let ring = look.fg;
                move |style| style.border_color(ring)
            })
            .cursor_pointer()
            .role(Role::Button)
            .aria_label("Set a new countdown")
            .aria_keyshortcuts("N")
            .child(div().absolute().inset(px(-2.0)).child(draw::ring(
                timer::progress(state, now),
                model::FOCUS_RING,
                5.0,
                look.track,
                fill_color,
            )))
            .child(time)
            .on_click(cx.listener(|host, _, window, cx| host.open_timer(window, cx)));
        let ring = reachable(ring, self.handles.get("focus-ring", live, cx));
        let now_of = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
        let clock = self.clock.clone();
        let (for_main, for_add, for_reset) = (clock.clone(), clock.clone(), clock);
        let main = button("focus-main", main, !matches!(state, Countdown::Running { .. }), self.handles.get("focus-main", live, cx), look)
            .w_full()
            .on_click(cx.listener(move |_, _, _, cx| {
                let now = now_of();
                for_main.update(cx, |clock, cx| clock.set(timer::toggle(timer::settle(clock.state(), now), now), cx));
            }));
        let more = button("focus-add", "+5 min", false, self.handles.get("focus-add", live, cx), look).flex_1().on_click(cx.listener(
            move |_, _, _, cx| {
                let now = now_of();
                for_add.update(cx, |clock, cx| clock.set(timer::add(timer::settle(clock.state(), now), 5 * 60_000, now), cx));
            },
        ));
        // Back to the duration a countdown begins with, whatever was added or asked for since.
        let reset = button("focus-reset", "Reset", false, self.handles.get("focus-reset", live, cx), look).flex_1().on_click(cx.listener(
            move |_, _, _, cx| {
                let duration = timer::starting(cx);
                for_reset.update(cx, |clock, cx| clock.set(Countdown::Idle { duration }, cx));
            },
        ));
        let buttons =
            div().flex_1().min_w_0().flex().flex_col().gap(px(8.0)).child(main).child(div().flex().gap(px(8.0)).child(more).child(reset));
        let top = div().h(px(model::FOCUS_RING)).flex().items_center().gap(px(14.0)).child(ring).child(buttons);
        let (quiet, pause) = {
            let settings = &cx.global::<Ain>().settings;
            (settings.flag("timer", crate::focus::QUIET, true), settings.flag("timer", crate::focus::PAUSE, true))
        };
        let switches = div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(self.switch("focus-quiet", "Quiet notifications", crate::focus::QUIET, quiet, live, look, cx))
            .child(self.switch("focus-pause", "Pause the music", crate::focus::PAUSE, pause, live, look, cx));
        let body = div().flex().flex_col().gap(px(12.0)).child(top).child(switches);
        Body { height: model::FOCUS_BODY, state: Some(model::focus_line(state).into()), action: None, content: body.into_any_element() }
    }

    /// A row with a switch at its end, bound to one of the timer's options.
    #[allow(clippy::too_many_arguments, reason = "a switch is its name, its option, its state and what it draws with")]
    fn switch(
        &mut self,
        id: &'static str,
        label: &'static str,
        option: &'static str,
        on: bool,
        live: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let knob = div().absolute().top(px(2.0)).left(px(if on { 16.0 } else { 2.0 })).size(px(16.0)).rounded_full().bg(gpui_kit::white());
        let track = div()
            .relative()
            .w(px(34.0))
            .h(px(20.0))
            .flex_none()
            .rounded(px(10.0))
            .bg(if on { look.accent } else { look.hover })
            .child(knob);
        let row = div()
            .id(id)
            .h(px(model::SWITCH_ROW))
            .px(px(6.0))
            .mx(px(-6.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .rounded(px(9.0))
            .border_2()
            .border_color(gpui_kit::transparent_black())
            .hover({
                let hover = look.track;
                move |row| row.bg(hover)
            })
            .focus_visible({
                let ring = look.fg;
                move |style| style.border_color(ring)
            })
            .cursor_pointer()
            .role(Role::Switch)
            .aria_label(label)
            .aria_toggled(if on { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(track)
            .on_click(cx.listener(move |_, _, _, cx| {
                crate::app::save(cx, |settings| settings.set_option("timer", option, serde_json::Value::Bool(!on)));
                // The session takes it up, or lets go, now rather than at the next beat.
                crate::focus::reconcile(cx);
            }));
        reachable(row, self.handles.get(id, live, cx)).into_any_element()
    }

    /// The month, from the island's calendar: the days' initials and a row for each week, the week
    /// numbers in a column of their own where weeks begin on Monday. Today wears a ring, not a fill:
    /// the number stays in the text's own color. The arrows move by a month.
    fn today(&mut self, live: bool, look: &Look, cx: &mut Context<Self>) -> Body {
        let locale = Locale::system();
        let today = local(self.data.now).date();
        let shown = month_away(today, self.data.months);
        let monday_first = locale.weeks_start_on_monday();
        let weeks = month(shown, today, monday_first);
        let initials = div().flex().h(px(model::INITIALS_ROW)).child(div().w(px(24.0)).flex_none()).children(
            locale.day_initials().into_iter().map(|initial| {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(look.muted)
                    .child(SharedString::from(initial))
            }),
        );
        let rows = weeks.iter().map(|week| {
            let number = if monday_first { week.iso.to_string() } else { String::new() };
            let days = week.days.iter().map(|day| {
                let mark = div()
                    .size(px(model::DAY_ROW))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .border_2()
                    .border_color(if day.today { look.accent } else { gpui_kit::transparent_black() })
                    .text_color(if day.in_month { look.fg } else { look.muted })
                    .when(day.today, |mark| mark.font_weight(FontWeight::BOLD))
                    .child(SharedString::from(day.number.to_string()));
                div().flex_1().h(px(model::DAY_ROW)).flex().items_center().justify_center().child(mark)
            });
            div()
                .flex()
                .h(px(model::DAY_ROW))
                .child(
                    div()
                        .w(px(24.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .text_size(px(10.5))
                        .text_color(look.muted)
                        .child(SharedString::from(number)),
                )
                .children(days)
        });
        let title = locale.month_year(&shown.to_zoned(local(self.data.now).time_zone().clone()).unwrap_or_else(|_| local(self.data.now)));
        let arrows = div()
            .flex()
            .gap(px(2.0))
            .my(px(-2.0))
            .child(
                icon_button("month-back", CHEV_LEFT, "Previous month", 24.0, true, self.handles.get("month-back", live, cx), look)
                    .on_click(cx.listener(|host, _, _, cx| host.browse(-1, cx))),
            )
            .child(
                icon_button("month-next", CHEV_RIGHT, "Next month", 24.0, true, self.handles.get("month-next", live, cx), look)
                    .on_click(cx.listener(|host, _, _, cx| host.browse(1, cx))),
            );
        let count = weeks.len();
        Body {
            height: model::month_body(count),
            state: Some(title.into()),
            action: Some(arrows.into_any_element()),
            content: div().flex().flex_col().mt(px(-4.0)).child(initials).children(rows).into_any_element(),
        }
    }

    /// What the computer just heard: the newest two lines, a click copies one, and a button starts
    /// or stops the listening.
    fn heard(&mut self, live: bool, look: &Look, cx: &mut Context<Self>) -> Body {
        let phase = self.data.hearing.clone();
        let now = self.data.now;
        let state = model::heard_state(&phase);
        let action = model::heard_button(&phase).map(|label| {
            let main = !matches!(phase, Hearing::Listening { .. });
            button("heard-toggle", label, main && label == "Listen", self.handles.get("heard-toggle", live, cx), look)
                .h(px(26.0))
                .px(px(10.0))
                .my(px(-3.0))
                .on_click(cx.listener(|host, _, _, cx| host.listen(cx)))
                .into_any_element()
        });
        let lines = model::latest_lines(&self.data.heard);
        if lines.is_empty() {
            let text = match &phase {
                Hearing::Error { message } => message.clone(),
                Hearing::NeedsModel => "Dictation's speech model isn't downloaded".into(),
                _ => "Nothing heard yet".into(),
            };
            return Body { height: model::EMPTY_BODY, state: Some(state.into()), action, content: plain(text, look) };
        }
        let rows: Vec<AnyElement> = lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let text = line.text.clone();
                let copied = self.data.copied.is_some_and(|(at, until)| at == index && until > now);
                let when = if copied { "Copied".to_string() } else { time_of(line.at) };
                let row = div()
                    .id(("heard", index))
                    .h(px(model::HEARD_ROW))
                    .px(px(6.0))
                    .mx(px(-6.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(9.0))
                    .border_2()
                    .border_color(gpui_kit::transparent_black())
                    .hover({
                        let hover = look.track;
                        move |row| row.bg(hover)
                    })
                    .focus_visible({
                        let ring = look.fg;
                        move |style| style.border_color(ring)
                    })
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(format!("Copy: {text}"))
                    .child(div().flex_1().min_w_0().truncate().child(SharedString::from(text.clone())))
                    .child(div().flex_none().text_size(px(11.0)).text_color(look.muted).child(SharedString::from(when)))
                    .on_click(cx.listener(move |host, _, _, cx| host.copy_heard(index, text.clone(), cx)));
                reachable(row, self.handles.get(&format!("heard:{index}"), live, cx)).into_any_element()
            })
            .collect();
        let count = rows.len();
        Body {
            height: model::stacked(count, model::HEARD_ROW, 0.0),
            state: Some(state.into()),
            action,
            content: div().flex().flex_col().mt(px(-4.0)).children(rows).into_any_element(),
        }
    }

    /// What the update panel says now, if there is anything for it to say.
    fn update_view(&self, cx: &Context<Self>) -> Option<model::UpdateView> {
        let put_off = cx.try_global::<super::PutOff>().map(|put_off| put_off.0.as_str());
        model::update_view(&self.data.update, put_off, self.data.installing)
    }

    /// A newer version, with the button that installs it and restarts, and one that puts it off.
    fn update(&mut self, live: bool, look: &Look, cx: &mut Context<Self>) -> Body {
        let Some(view) = self.update_view(cx) else {
            // Folding away, with nothing left to say: the frame's height is what is drawn.
            return Body { height: model::UPDATE_BODY, state: None, action: None, content: div().into_any_element() };
        };
        let notes = div()
            .h(px(model::UPDATE_NOTES))
            .mt(px(-2.0))
            .overflow_hidden()
            .text_size(px(12.0))
            .line_height(px(17.0))
            .text_color(if view.action == model::UpdateAction::Releases { look.fg } else { look.muted })
            .line_clamp(2)
            .child(SharedString::from(view.text.clone()));
        let main =
            button("update-main", view.label, view.action == model::UpdateAction::Install, self.handles.get("update-main", live, cx), look)
                .flex_1();
        let main = match view.action {
            model::UpdateAction::Install => main.on_click(cx.listener(|host, _, _, cx| host.install_update(cx))),
            model::UpdateAction::Releases => main.on_click(cx.listener(|host, _, _, cx| host.see_releases(cx))),
            model::UpdateAction::Busy => main.opacity(0.6),
        };
        let mut buttons = div().flex().gap(px(8.0)).child(main);
        if view.later {
            buttons = buttons.child(
                button("update-later", "Later", false, self.handles.get("update-later", live, cx), look)
                    .on_click(cx.listener(|host, _, _, cx| host.put_off_update(cx))),
            );
        }
        Body {
            height: model::UPDATE_BODY,
            state: Some(view.state.into()),
            action: None,
            content: div().flex().flex_col().gap(px(6.0)).child(notes).child(buttons).into_any_element(),
        }
    }

    /// The notifications of each app, newest first: pressing a row does what the notification offers
    /// (or takes it away where it offers nothing), the cross takes the whole row away.
    fn notifications(&mut self, live: bool, look: &Look, cx: &mut Context<Self>) -> Body {
        let groups = model::grouped(&self.data.history);
        let state = model::unread_line(&self.data.history);
        if groups.is_empty() {
            return Body { height: model::EMPTY_BODY, state: None, action: None, content: plain("Nothing new", look) };
        }
        let center = Arc::clone(&cx.global::<Ain>().services.notifications);
        let now = self.data.now;
        let rows: Vec<AnyElement> =
            groups
                .iter()
                .take(model::MOST_ROWS)
                .enumerate()
                .map(|(index, group)| {
                    let (for_row, for_cross) = (Arc::clone(&center), Arc::clone(&center));
                    let (newest, action) =
                        (group.ids.first().cloned().unwrap_or_default(), group.action.as_ref().map(|action| action.0.clone()));
                    let (ids, label) = (group.ids.clone(), group.label.clone());
                    let name = div()
                        .truncate()
                        .flex()
                        .gap(px(5.0))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(group.label.clone()))
                        .when(group.count > 1, |name| {
                            name.child(
                                div()
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(look.muted)
                                    .child(SharedString::from(format!("· {}", group.count))),
                            )
                        });
                    let text =
                        div().flex_1().min_w_0().flex().flex_col().child(name).child(
                            div().truncate().text_size(px(12.0)).text_color(look.muted).child(SharedString::from(group.latest.clone())),
                        );
                    let tile = div()
                        .size(px(28.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.0))
                        .bg(look.track)
                        .child(crate::notices::icon(&group.icon).size(px(15.0)).text_color(look.fg));
                    let row = div()
                        .id(("note", index))
                        .h(px(model::NOTE_ROW))
                        .flex_1()
                        .min_w_0()
                        .px(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .rounded(px(9.0))
                        .border_2()
                        .border_color(gpui_kit::transparent_black())
                        .hover({
                            let hover = look.track;
                            move |row| row.bg(hover)
                        })
                        .focus_visible({
                            let ring = look.fg;
                            move |style| style.border_color(ring)
                        })
                        .cursor_pointer()
                        .role(Role::Button)
                        .aria_label(SharedString::from(format!("{label}: {}", group.latest)))
                        .child(tile)
                        .child(text)
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.0))
                                .text_color(look.muted)
                                .child(SharedString::from(ago(now.saturating_sub(group.at)))),
                        )
                        .on_click(move |_, _, _| match &action {
                            Some(action) => for_row.act(&newest, action),
                            None => for_row.remove(&newest),
                        });
                    let row = reachable(row, self.handles.get(&format!("note:{index}"), live, cx));
                    let cross = icon_button(
                        ("note-dismiss", index),
                        CLOSE,
                        "Dismiss",
                        28.0,
                        true,
                        self.handles.get(&format!("note-dismiss:{index}"), live, cx),
                        look,
                    )
                    .on_click(move |_, _, _| {
                        for id in &ids {
                            for_cross.remove(id);
                        }
                    });
                    div().flex().items_center().gap(px(2.0)).child(row).child(cross).into_any_element()
                })
                .collect();
        let count = rows.len();
        let clear = {
            let center = Arc::clone(&center);
            button("notes-clear", "Clear", false, self.handles.get("notes-clear", live, cx), look)
                .h(px(26.0))
                .px(px(10.0))
                .my(px(-3.0))
                .on_click(move |_, _, _| center.clear())
        };
        Body {
            height: model::stacked(count, model::NOTE_ROW, 0.0),
            state: (!state.is_empty()).then(|| state.into()),
            action: Some(clear.into_any_element()),
            content: div().flex().flex_col().mt(px(-4.0)).children(rows).into_any_element(),
        }
    }

    /// The actions reached for most, each with the keys that run it. The overview leaves first, so
    /// the action finds the screen as it was before it.
    fn quick(&mut self, live: bool, look: &Look, cx: &mut Context<Self>) -> Body {
        let chosen = cx.global::<Ain>().settings.shortcuts.clone();
        let entries = shortcuts::entries();
        let rows: Vec<AnyElement> = model::QUICK
            .iter()
            .enumerate()
            .filter_map(|(at, id)| entries.iter().find(|entry| entry.id() == *id).map(|entry| (at, entry)))
            .map(|(at, entry)| {
                let caps: Vec<String> = shortcuts::shortcut_of(entry, &chosen).map(|keys| shortcuts::keycaps(&keys)).unwrap_or_default();
                let label = entry.command.label;
                let row = div()
                    .id(("quick", at))
                    .h(px(model::QUICK_ROW))
                    .px(px(6.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(9.0))
                    .border_2()
                    .border_color(gpui_kit::transparent_black())
                    .hover({
                        let hover = look.track;
                        move |row| row.bg(hover)
                    })
                    .focus_visible({
                        let ring = look.fg;
                        move |style| style.border_color(ring)
                    })
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(if caps.is_empty() { label.to_string() } else { format!("{label}, {}", caps.join("+")) })
                    .child(ui::icon(entry.widget.icon).size(px(16.0)).text_color(look.muted))
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(div().flex().flex_none().gap(px(3.0)).children(caps.into_iter().map(|cap| key(cap, look))))
                    .on_click(cx.listener(move |host, _, window, cx| host.leave(Then::Quick(at), window, cx)));
                reachable(row, self.handles.get(&format!("quick:{at}"), live, cx)).into_any_element()
            })
            .collect();
        if rows.is_empty() {
            return Body { height: model::EMPTY_BODY, state: None, action: None, content: plain("No quick action on this computer", look) };
        }
        let count = rows.len();
        Body {
            height: model::stacked(count, model::QUICK_ROW, 0.0),
            state: None,
            action: None,
            content: div().flex().flex_col().mt(px(-4.0)).children(rows).into_any_element(),
        }
    }

    fn machine(&self, look: &Look) -> Body {
        let Some(stats) = self.data.stats else {
            return Body { height: model::EMPTY_BODY, state: None, action: None, content: plain("Reading the machine…", look) };
        };
        let line = |label: &'static str, part: f32, value: String, id: &'static str| {
            let high = part > 0.85;
            div()
                .h(px(22.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(div().w(px(32.0)).flex_none().text_size(px(12.0)).text_color(look.muted).child(label))
                .child(meter(id, part, if high { look.warn } else { look.fg }, look))
                .child(div().w(px(84.0)).flex_none().text_size(px(12.0)).text_right().child(SharedString::from(value)))
        };
        let network = div()
            .h(px(22.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(div().w(px(32.0)).flex_none().text_size(px(12.0)).text_color(look.muted).child("Net"))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_between()
                    .text_size(px(12.0))
                    .child(SharedString::from(format!("↓ {}", model::rate(stats.rx_per_sec))))
                    .child(SharedString::from(format!("↑ {}", model::rate(stats.tx_per_sec)))),
            );
        let body = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(line("CPU", stats.cpu / 100.0, format!("{} %", model::percent(stats.cpu / 100.0)), "cpu"))
            .child(line("RAM", model::memory_part(stats.mem_used, stats.mem_total), model::memory(stats.mem_used, stats.mem_total), "ram"))
            .child(network);
        Body { height: model::stacked(3, 22.0, 6.0), state: None, action: None, content: body.into_any_element() }
    }

    fn privacy(&self, look: &Look) -> Body {
        let Some(usage) = &self.data.usage else {
            return Body {
                height: 34.0,
                state: None,
                action: None,
                content: div().text_color(look.muted).child("This system doesn't say who uses the microphone").into_any_element(),
            };
        };
        let (line, active) = model::privacy_line(&usage.mic, &usage.camera);
        let dot = div().mt(px(5.0)).size(px(8.0)).flex_none().rounded_full().bg(if active { look.warn } else { look.track });
        let body = div().h(px(34.0)).flex().items_start().gap(px(10.0)).child(dot).child(
            div().flex_1().min_w_0().line_clamp(2).text_color(if active { look.fg } else { look.muted }).child(SharedString::from(line)),
        );
        Body {
            height: 34.0,
            state: Some(if active { "in use".into() } else { "idle".into() }),
            action: None,
            content: body.into_any_element(),
        }
    }

    /// The keys that work here, under the panels. The last says how to leave with the command's own shortcut.
    pub(super) fn hint(&self, look: &Look, arrival: Arrival, cx: &App) -> Div {
        let item = |keys: Vec<String>, what: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().flex().items_center().gap(px(3.0)).children(keys.into_iter().map(|name| key(name, look))))
                .child(div().text_size(px(12.0)).text_color(look.muted).child(what))
        };
        let own = shortcuts::entries()
            .into_iter()
            .find(|entry| entry.id() == super::COMMAND)
            .and_then(|entry| shortcuts::shortcut_of(&entry, &cx.global::<Ain>().settings.shortcuts))
            .map(|shortcut| shortcuts::keycaps(&shortcut));
        let keys = div()
            .id("hint")
            .flex()
            .items_center()
            .gap(px(18.0))
            .px(px(16.0))
            .h(px(34.0))
            .rounded_full()
            .border_1()
            .border_color(faded(look.palette.fg, 0.10))
            .bg(color(look.palette.bg))
            .child(item(vec!["Tab".into()], "next control"))
            .child(item(vec!["/".into()], "search"))
            .child(item(vec!["C".into()], "chat"))
            .child(item(vec!["Esc".into()], "back"))
            .children(own.map(|own| item(own, "close")));
        let keys = motion::present(keys, "hint", arrival.target, arrival.config, (0.0, 10.0));
        div().absolute().bottom(px(24.0)).left_0().right_0().flex().justify_center().child(keys)
    }
}

/// An element id made of a kind of element and which one.
fn named(kind: &'static str, which: &str) -> ElementId {
    ElementId::Name(format!("{kind}:{which}").into())
}

fn index_of(panel: Panel) -> usize {
    Panel::ALL.iter().position(|other| *other == panel).unwrap_or_default()
}

/// A key's name, as a small keycap.
fn key(name: impl Into<SharedString>, look: &Look) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(px(18.0))
        .h(px(18.0))
        .px(px(5.0))
        .rounded(px(5.0))
        .text_size(px(11.0))
        .text_color(look.muted)
        .border_1()
        .border_color(faded(look.palette.fg, 0.22))
        .child(name.into())
}

fn divider(look: &Look) -> Div {
    div().w(px(1.0)).h(px(20.0)).mx(px(8.0)).flex_none().bg(faded(look.palette.fg, 0.12))
}

/// The time and the date, as the system's clock says them.
fn clock(at: &Zoned, locale: Locale, format: &str, look: &Look) -> Div {
    div()
        .flex()
        .items_baseline()
        .gap(px(8.0))
        .child(div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(locale.time(at, format))))
        .child(div().text_size(px(12.0)).text_color(look.muted).child(SharedString::from(locale.long_date(at))))
}

/// A slider: a track filled up to a thumb. Pressing it sets the level and dragging follows the
/// pointer wherever it goes in the window; with the keyboard, the arrows move it by 5 and Home and
/// End go to 0 and 100.
#[allow(clippy::too_many_arguments, reason = "a slider is all of this, and nothing else shares it")]
fn slider(
    id: (&'static str, usize),
    source: Option<String>,
    level: f32,
    muted: bool,
    name: String,
    focus: Option<FocusHandle>,
    look: &Look,
    cx: &mut Context<Host>,
) -> impl IntoElement + use<> {
    let host = cx.entity().downgrade();
    let (fg, track, ring) = (if muted { look.muted } else { look.fg }, look.track, look.fg);
    let keys_source = source.clone();
    let surface = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds: Bounds<Pixels>, hitbox, window, _| {
            let width = f32::from(bounds.size.width);
            let top = bounds.origin.y + (bounds.size.height - px(TRACK)) / 2.0;
            let thumb = volume::thumb_at(level, width);
            let bar = |length: f32| Bounds::new(point(bounds.origin.x, top), size(px(length), px(TRACK)));
            window.paint_quad(fill(bar(width), track).corner_radii(px(TRACK / 2.0)));
            window.paint_quad(fill(bar(thumb), fg).corner_radii(px(TRACK / 2.0)));
            let knob = Bounds::new(
                point(bounds.origin.x + px(thumb - THUMB / 2.0), bounds.origin.y + (bounds.size.height - px(THUMB)) / 2.0),
                size(px(THUMB), px(THUMB)),
            );
            window.paint_quad(fill(knob, fg).corner_radii(px(THUMB / 2.0)));

            let level_under = move |position: gpui_kit::Point<Pixels>| volume::level_at(f32::from(position.x - bounds.origin.x), width);
            window.on_mouse_event({
                let (host, source) = (host.clone(), source.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                        let _ = host.update(cx, |host, cx| host.set_level(source.clone(), level_under(event.position), cx));
                    }
                }
            });
            window.on_mouse_event({
                let (host, source) = (host.clone(), source.clone());
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let _ = host.update(cx, |host, cx| {
                        let dragging = host.data.held.as_ref().is_some_and(|(held, _)| *held == source);
                        if !dragging {
                            return;
                        }
                        // The button may have been released outside the window, where no one said so.
                        if event.pressed_button == Some(MouseButton::Left) {
                            host.set_level(source.clone(), level_under(event.position), cx);
                        } else {
                            host.release_level(cx);
                        }
                    });
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    let _ = host.update(cx, |host, cx| host.release_level(cx));
                }
            });
        },
    )
    .size_full();

    let step = move |host: &mut Host, source: &Option<String>, to: f32, cx: &mut Context<Host>| {
        host.set_level(source.clone(), to.clamp(0.0, 1.0), cx);
        host.release_level(cx);
    };
    let percent = model::percent(level);
    let slider = div()
        .id(id)
        .h(px(20.0))
        .w_full()
        .rounded(px(6.0))
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |style| style.border_color(ring))
        .role(Role::Slider)
        .aria_label(SharedString::from(format!("{name} volume")))
        .aria_numeric_value(f64::from(percent))
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(100.0)
        .aria_numeric_value_step(5.0)
        .on_key_down(cx.listener(move |host, event: &KeyDownEvent, _, cx| {
            let by: f32 = match event.keystroke.key.as_str() {
                "left" | "down" => -0.05,
                "right" | "up" => 0.05,
                "home" => -1.0,
                "end" => 1.0,
                _ => return,
            };
            cx.stop_propagation();
            let now = host
                .data
                .sources
                .iter()
                .find(|held| Some(&held.id) == keys_source.as_ref())
                .map(|held| held.level)
                .or_else(|| keys_source.is_none().then(|| host.data.output.as_ref().map_or(level, |output| output.level)));
            let base = now.unwrap_or(level);
            step(
                host,
                &keys_source,
                if by.abs() >= 1.0 { if by < 0.0 { 0.0 } else { 1.0 } } else { (base * 20.0 + by * 20.0).round() / 20.0 },
                cx,
            );
        }))
        .child(surface);
    reachable(slider, focus)
}
