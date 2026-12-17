//! What a widget hands the overview when it draws its own panel: the body, and the few parts
//! every body is made of. The overview supplies the frame (icon, name, the slot that glides).

use gpui_kit::{
    AnimationExt, AnyElement, App, Div, ElementId, FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, SpringAnimation, Stateful, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, relative,
};

use crate::{
    motion,
    ui::{self, Look},
};

/// What a panel is drawn with: how things look, whether its controls are live (reached with the
/// keyboard) and where their focus handles are kept, which is the overview's, not the widget's.
pub struct PanelCx<'a> {
    pub look: &'a Look,
    pub live: bool,
    /// Whether the overview's chat is on the screen: what there is to do with the agent is done there.
    pub chat: bool,
    handles: &'a mut Handles,
}

impl<'a> PanelCx<'a> {
    pub fn new(look: &'a Look, live: bool, chat: bool, handles: &'a mut Handles) -> Self {
        Self { look, live, chat, handles }
    }

    /// The focus handle of the control called `key`, when the panels are live.
    pub fn focus(&mut self, key: &str, cx: &mut App) -> Option<FocusHandle> {
        self.handles.get(key, self.live, cx)
    }
}

/// What a panel's widget asks of the overview, for what only the overview can do: a dialog in the
/// middle of the screen, which it hosts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// A new countdown, of any length.
    Timer,
    /// The agent's chat, or its own window where there is no room for the chat.
    Ask,
    /// The request the agent waits on an answer for.
    Review,
}

/// The wishes made and not yet heard. The overview takes them as they come; a widget never knows whether it did.
#[derive(Default)]
pub struct Wishes(Vec<Wish>);

impl gpui_kit::Global for Wishes {}

impl Wishes {
    /// The wishes made since the last time, oldest first.
    pub fn take(cx: &mut App) -> Vec<Wish> {
        if !cx.has_global::<Self>() || cx.global::<Self>().0.is_empty() {
            return Vec::new();
        }
        std::mem::take(&mut cx.global_mut::<Self>().0)
    }
}

/// Asks the overview for `wish`. Nothing happens when the overview is not up: a panel only
/// exists in it, so there is nobody to ask from.
pub fn wish(cx: &mut App, wish: Wish) {
    cx.default_global::<Wishes>().0.push(wish);
}

/// How tall a panel's body is when it has only a line to say.
pub use crate::surfaces::overview::model::EMPTY_BODY;

/// What a panel's body comes to: how tall it is, what its header says at the end, and the body.
pub struct PanelBody {
    pub height: f32,
    pub state: Option<SharedString>,
    /// A button at the end of the header.
    pub action: Option<AnyElement>,
    pub content: AnyElement,
}

impl PanelBody {
    /// A body of one line, when there is nothing else to show.
    pub fn plain(text: impl Into<SharedString>, look: &Look) -> Self {
        Self { height: EMPTY_BODY, state: None, action: None, content: plain(text, look) }
    }
}

/// One muted line, as tall as an empty body.
pub fn plain(text: impl Into<SharedString>, look: &Look) -> AnyElement {
    div().h(px(EMPTY_BODY)).flex().items_center().text_size(px(12.0)).text_color(look.muted).child(text.into()).into_any_element()
}

/// A slim bar filled to `part` (0–1); the fill glides to each new value.
pub fn meter(id: impl Into<ElementId>, part: f32, fill_color: Hsla, look: &Look) -> impl IntoElement {
    let id = id.into();
    div().h(px(4.0)).flex_1().rounded_full().bg(look.track).overflow_hidden().child(
        div().h_full().rounded_full().bg(fill_color).with_spring(
            id,
            SpringAnimation::new(motion::GLIDE).to(part).from(part),
            |fill, value| fill.w(relative(value.clamp(0.0, 1.0))),
        ),
    )
}

/// The bar's buttons and the panels' own, tall.
pub const BUTTON: f32 = 32.0;

/// A text button of the panels: a rounded chip. `primary` fills it with the accent, the one thing
/// the panel wants done. It is reached with the keyboard while the panels are live, and says so
/// with a ring when it is.
pub fn button(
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
pub fn disabled_button(id: impl Into<ElementId>, label: impl Into<SharedString>, look: &Look) -> Stateful<Div> {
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
pub fn icon_button(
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
pub fn reachable<E: StatefulInteractiveElement>(element: E, focus: Option<FocusHandle>) -> E {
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
