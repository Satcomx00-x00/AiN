//! What the settings pages are drawn with: a page's frame, groups of rows, and the controls
//! that keep a state of their own (sliders, drop-downs, text boxes) with their subscriptions.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, App, AppContext, Bounds, Context, Div, Entity, Focusable, FontWeight, Global, IntoElement, ParentElement, Pixels,
    SharedString, Styled, Subscription, Window, canvas,
    component::{
        ActiveTheme, IndexPath, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        searchable_list::SearchableListItem,
        select::{Select, SelectEvent, SelectState},
        slider::{Slider, SliderEvent, SliderState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
    px,
};

use crate::{config::Range, theme::parse_hex, ui};

/// A page: its title, one line saying what it is for, then its groups.
pub fn page(title: impl Into<SharedString>, lead: impl Into<SharedString>, cx: &App) -> Div {
    v_flex().gap_5().child(
        v_flex()
            .gap_1()
            .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(title.into()))
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child(lead.into())),
    )
}

/// A bordered card: what a group's rows sit in.
pub fn card(cx: &App) -> Div {
    v_flex().rounded(px(10.0)).border_1().border_color(cx.theme().border).bg(cx.theme().secondary.opacity(0.35)).overflow_hidden()
}

/// Settings that belong together, in a card under a title saying what they are about.
pub fn group(title: Option<&'static str>, rows: Vec<AnyElement>, cx: &App) -> Div {
    let border = cx.theme().border;
    let rows = rows
        .into_iter()
        .enumerate()
        .map(|(at, row)| div().when_some((at > 0).then_some(border), |row, border| row.border_t_1().border_color(border)).child(row));
    v_flex().gap_2().children(title.map(|title| subhead(title, cx))).child(card(cx).children(rows))
}

/// A group's title.
pub fn subhead(title: impl Into<SharedString>, cx: &App) -> Div {
    div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(cx.theme().muted_foreground).child(title.into())
}

/// A label with its hint under it: the left side of a row.
pub fn caption(label: impl Into<SharedString>, hint: impl Into<SharedString>, cx: &App) -> Div {
    let hint: SharedString = hint.into();
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_0p5()
        .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label.into()))
        .when(!hint.is_empty(), |caption| caption.child(div().text_xs().text_color(cx.theme().muted_foreground).child(hint)))
}

/// The row a search result leads to, by its label: lit, and brought into view once drawn.
#[derive(Default)]
pub struct Sought {
    pub label: Option<SharedString>,
    /// Where the row was drawn, in the window; `None` until it is.
    pub seen: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Global for Sought {}

/// `row`, lit when it is the one a search result led to.
pub fn sought(row: Div, label: &str, cx: &App) -> Div {
    let Some(sought) = cx.try_global::<Sought>().filter(|sought| sought.label.as_deref() == Some(label)) else { return row };
    let seen = sought.seen.clone();
    row.relative()
        .bg(cx.theme().primary.opacity(0.16))
        .child(canvas(move |bounds, _, _| seen.set(Some(bounds)), |_, (), _, _| {}).absolute().top_0().left_0().size_full())
}

/// One setting: its label and hint on the left, its control on the right.
pub fn row(label: impl Into<SharedString>, hint: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> AnyElement {
    let label: SharedString = label.into();
    let row = h_flex()
        .items_center()
        .justify_between()
        .gap_4()
        .px_4()
        .py_3()
        .child(caption(label.clone(), hint, cx))
        .child(div().flex_none().child(control));
    sought(row, &label, cx).into_any_element()
}

/// One setting whose control takes the row's whole width, under its label.
pub fn wide_row(label: impl Into<SharedString>, hint: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> AnyElement {
    let label: SharedString = label.into();
    let row = v_flex().gap_2().px_4().py_3().child(caption(label.clone(), hint, cx)).child(control);
    sought(row, &label, cx).into_any_element()
}

/// A small note under a group.
pub fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_xs().text_color(cx.theme().muted_foreground).child(text.into())
}

/// A widget's or a section's icon in a rounded tile, as cards and lists show it.
pub fn tile(icon: &'static str, cx: &App) -> Div {
    div()
        .size(px(30.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .bg(cx.theme().secondary)
        .child(ui::icon(icon).text_color(cx.theme().foreground))
}

/// A small tag: where a widget shows, a provider's kind.
pub fn badge(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex_none()
        .px_2()
        .py_0p5()
        .rounded(px(6.0))
        .bg(cx.theme().secondary)
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// One choice among a few, as buttons side by side: the chosen one is lit.
pub fn segmented<V: 'static>(
    id: &'static str,
    choices: &[(&'static str, &'static str)],
    chosen: &str,
    cx: &mut Context<V>,
    on_pick: impl Fn(&mut V, &'static str, &mut Window, &mut Context<V>) + Clone + 'static,
) -> Div {
    h_flex().gap_1().children(choices.iter().enumerate().map(|(at, &(value, label))| {
        let on_pick = on_pick.clone();
        let button = Button::new((id, at)).label(label).small();
        let button = if value == chosen { button.primary() } else { button.ghost() };
        button.on_click(cx.listener(move |view, _, window, cx| on_pick(view, value, window, cx)))
    }))
}

/// A whole number on a slider, with its value and unit beside it.
pub struct Number {
    state: Entity<SliderState>,
    _changed: Subscription,
}

impl Number {
    /// A slider over `min..=max` at `value`; `on_change` gets every new value while it is dragged.
    pub fn new(min: f32, max: f32, step: f32, value: f32, cx: &mut App, on_change: impl Fn(f32, &mut App) + 'static) -> Self {
        let state = cx.new(|_| SliderState::new().min(min).max(max).step(step).default_value(value));
        let mut last = value;
        let changed = cx.subscribe(&state, move |_, event: &SliderEvent, cx| {
            let SliderEvent::Change(value) = event else { return };
            // A drag reports the same step many times: one save per step.
            if value.end() != last {
                last = value.end();
                on_change(last, cx);
            }
        });
        Self { state, _changed: changed }
    }

    /// A slider over one of the settings' ranges.
    pub fn in_range(range: Range, value: u32, cx: &mut App, on_change: impl Fn(u32, &mut App) + 'static) -> Self {
        Self::new(range.min as f32, range.max as f32, range.step as f32, value as f32, cx, move |value, cx| {
            on_change(value.round().clamp(range.min as f32, range.max as f32) as u32, cx)
        })
    }

    /// Shows `value`, when the settings changed somewhere else.
    pub fn sync(&self, value: f32, window: &mut Window, cx: &mut App) {
        if self.state.read(cx).value().end() != value {
            self.state.update(cx, |state, cx| state.set_value(value, window, cx));
        }
    }

    pub fn render(&self, unit: &str, cx: &App) -> Div {
        let value = self.state.read(cx).value().end();
        let shown = if value.fract() == 0.0 { format!("{value:.0}") } else { format!("{value}") };
        let text = if unit.is_empty() { shown } else { format!("{shown} {unit}") };
        h_flex()
            .items_center()
            .gap_3()
            .child(Slider::new(&self.state).w(px(190.0)))
            .child(div().w(px(64.0)).flex_none().text_sm().text_right().text_color(cx.theme().muted_foreground).child(text))
    }
}

/// One line of a drop-down: what is stored, and what is shown for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub value: SharedString,
    pub label: SharedString,
}

impl Choice {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { value: value.into(), label: label.into() }
    }
}

impl SearchableListItem for Choice {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

/// A drop-down to pick one of a list.
pub struct Picker {
    state: Entity<SelectState<Vec<Choice>>>,
    _picked: Subscription,
}

impl Picker {
    /// A drop-down of `choices` showing `chosen`; with a search box when `searchable` (long lists).
    pub fn new(
        choices: Vec<Choice>,
        chosen: &str,
        searchable: bool,
        window: &mut Window,
        cx: &mut App,
        on_pick: impl Fn(&str, &mut App) + 'static,
    ) -> Self {
        let at = choices.iter().position(|choice| choice.value.as_ref() == chosen).map(IndexPath::new);
        let state = cx.new(|cx| SelectState::new(choices, at, window, cx).searchable(searchable));
        let picked = cx.subscribe(&state, move |_, event: &SelectEvent<Vec<Choice>>, cx| {
            let SelectEvent::Confirm(Some(value)) = event else { return };
            on_pick(value, cx);
        });
        Self { state, _picked: picked }
    }

    /// What is chosen now.
    pub fn value(&self, cx: &App) -> Option<SharedString> {
        self.state.read(cx).selected_value().cloned()
    }

    /// Shows `chosen`, when the settings changed somewhere else.
    pub fn sync(&self, chosen: &str, window: &mut Window, cx: &mut App) {
        if self.value(cx).as_deref() != Some(chosen) {
            let chosen = SharedString::from(chosen.to_string());
            self.state.update(cx, |state, cx| state.set_selected_value(&chosen, window, cx));
        }
    }

    pub fn render(&self, width: f32) -> Div {
        div().w(px(width)).child(Select::new(&self.state))
    }
}

/// One line of a drop-down whose lines say more: what is stored, its name, and what the list says beside it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub value: SharedString,
    pub label: SharedString,
    /// One line under the name; "" for none.
    pub detail: SharedString,
    /// A figure at the end of the line (a size); "" for none.
    pub meta: SharedString,
    /// A small tag ("Downloaded"); "" for none.
    pub badge: SharedString,
}

impl Entry {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { value: value.into(), label: label.into(), ..Self::default() }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn meta(mut self, meta: impl Into<SharedString>) -> Self {
        self.meta = meta.into();
        self
    }

    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = badge.into();
        self
    }
}

impl SearchableListItem for Entry {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, tag) = (theme.muted_foreground, theme.secondary);
        // The list sizes a line to what it holds: the figure goes before the detail, which may be cut short.
        let under = [self.meta.as_ref(), self.detail.as_ref()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" · ");
        let name = h_flex().items_center().gap_2().child(self.label.clone()).when(!self.badge.is_empty(), |name| {
            name.child(div().flex_none().px_1p5().rounded(px(5.0)).bg(tag).text_xs().text_color(muted).child(self.badge.clone()))
        });
        v_flex().min_w_0().child(name).when(!under.is_empty(), |line| line.child(div().text_xs().text_color(muted).truncate().child(under)))
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

/// The narrowest a menu's list opens: room for a line's detail.
const MENU_WIDTH: f32 = 340.0;

/// A drop-down whose lines can change while it is shown (models get downloaded, screens plugged in).
pub struct Menu {
    entries: Vec<Entry>,
    state: Entity<SelectState<Vec<Entry>>>,
    _picked: Subscription,
}

impl Menu {
    /// A drop-down of `entries` showing `chosen`; `on_pick` gets the value picked.
    pub fn new<V: 'static>(
        entries: Vec<Entry>,
        chosen: &str,
        window: &mut Window,
        cx: &mut Context<V>,
        on_pick: impl Fn(&mut V, &str, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let at = position(&entries, chosen);
        let state = cx.new(|cx| SelectState::new(entries.clone(), at, window, cx));
        let picked = cx.subscribe_in(&state, window, move |view, _, event: &SelectEvent<Vec<Entry>>, window, cx| {
            let SelectEvent::Confirm(Some(value)) = event else { return };
            on_pick(view, value, window, cx);
        });
        Self { entries, state, _picked: picked }
    }

    /// Lists `entries` with `chosen` picked, or nothing picked when it isn't one of them.
    pub fn show(&mut self, entries: Vec<Entry>, chosen: &str, window: &mut Window, cx: &mut App) {
        if entries != self.entries {
            self.entries = entries.clone();
            self.state.update(cx, |state, cx| state.set_items(entries, window, cx));
        }
        let wanted = position(&self.entries, chosen);
        if self.state.read(cx).selected_index(cx) != wanted {
            self.state.update(cx, |state, cx| state.set_selected_index(wanted, window, cx));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The drop-down, `width` px wide.
    pub fn render(&self, width: f32, placeholder: &'static str) -> Div {
        div().w(px(width)).child(Select::new(&self.state).placeholder(placeholder).menu_width(px(width.max(MENU_WIDTH))))
    }
}

fn position(entries: &[Entry], chosen: &str) -> Option<IndexPath> {
    entries.iter().position(|entry| entry.value.as_ref() == chosen).map(IndexPath::new)
}

/// Where an edit of a text box stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// A key was typed.
    Typing,
    /// Enter was pressed, or the box was left: what it holds is meant.
    Done,
}

enum Editor {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}

/// A box to type text in: one line, or several.
pub struct TextBox {
    editor: Editor,
    _edited: Subscription,
}

impl TextBox {
    /// A one-line box holding `value`; `masked` hides what is typed. `on_edit` hears every key
    /// and the end of the edit, with the text as it stands.
    pub fn line<V: 'static>(
        value: &str,
        placeholder: &str,
        masked: bool,
        window: &mut Window,
        cx: &mut Context<V>,
        on_edit: impl Fn(&mut V, Edit, &str, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let (value, placeholder) = (value.to_string(), placeholder.to_string());
        let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value).masked(masked));
        let edited = cx.subscribe_in(&state, window, move |view, state, event: &InputEvent, window, cx| {
            let Some(edit) = edit_of(event) else { return };
            let text = state.read(cx).value();
            on_edit(view, edit, &text, window, cx);
        });
        Self { editor: Editor::Line(state), _edited: edited }
    }

    /// A box of several lines holding `value`, growing with what it holds.
    pub fn area<V: 'static>(
        value: &str,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<V>,
        on_edit: impl Fn(&mut V, Edit, &str, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let (value, placeholder) = (value.to_string(), placeholder.to_string());
        let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8).placeholder(placeholder).default_value(value));
        let edited = cx.subscribe_in(&state, window, move |view, state, event: &InputEvent, window, cx| {
            // Enter adds a line here: only leaving the box ends the edit.
            let edit = match event {
                InputEvent::Change => Edit::Typing,
                InputEvent::Blur => Edit::Done,
                _ => return,
            };
            let text = state.read(cx).value();
            on_edit(view, edit, &text, window, cx);
        });
        Self { editor: Editor::Area(state), _edited: edited }
    }

    /// The text as it stands.
    pub fn text(&self, cx: &App) -> SharedString {
        match &self.editor {
            Editor::Line(state) => state.read(cx).value(),
            Editor::Area(state) => state.read(cx).value(),
        }
    }

    fn focused(&self, window: &Window, cx: &App) -> bool {
        match &self.editor {
            Editor::Line(state) => state.read(cx).focus_handle(cx).is_focused(window),
            Editor::Area(state) => state.read(cx).focus_handle(cx).is_focused(window),
        }
    }

    /// Replaces what the box holds.
    pub fn set(&self, value: &str, window: &mut Window, cx: &mut App) {
        let value = value.to_string();
        match &self.editor {
            Editor::Line(state) => state.update(cx, |state, cx| state.set_value(value, window, cx)),
            Editor::Area(state) => state.update(cx, |state, cx| state.set_value(value, window, cx)),
        }
    }

    /// Shows `value`, when the settings changed somewhere else. While it is being typed in, the
    /// box is left alone: what is typed there is saved when the edit ends.
    pub fn sync(&self, value: &str, window: &mut Window, cx: &mut App) {
        if !self.focused(window, cx) && self.text(cx).as_ref() != value {
            self.set(value, window, cx);
        }
    }

    /// The box, `width` px wide (several lines take the whole width).
    pub fn render(&self, width: f32) -> Div {
        match &self.editor {
            Editor::Line(state) => div().w(px(width)).child(Input::new(state)),
            Editor::Area(_) => self.render_wide(),
        }
    }

    /// The box, as wide as what it is in.
    pub fn render_wide(&self) -> Div {
        match &self.editor {
            Editor::Line(state) => div().w_full().child(Input::new(state)),
            Editor::Area(state) => div().w_full().child(Textarea::new(state)),
        }
    }

    /// As `render_wide`, with a button to show what is hidden.
    pub fn render_masked(&self) -> Div {
        match &self.editor {
            Editor::Line(state) => div().w_full().child(Input::new(state).mask_toggle()),
            Editor::Area(_) => self.render_wide(),
        }
    }
}

fn edit_of(event: &InputEvent) -> Option<Edit> {
    match event {
        InputEvent::Change => Some(Edit::Typing),
        InputEvent::PressEnter { .. } | InputEvent::Blur => Some(Edit::Done),
        InputEvent::Focus => None,
    }
}

/// A color's box with the color itself beside it, and a way back to `fallback` when it differs.
pub fn color_field(
    id: &'static str,
    text: &TextBox,
    color: &str,
    fallback: &str,
    cx: &App,
    on_reset: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let swatch = parse_hex(color).map_or(cx.theme().secondary, ui::color);
    h_flex()
        .items_center()
        .gap_2()
        .when(color != fallback, |field| {
            field.child(Button::new((id, 0usize)).label("Reset").ghost().small().on_click(move |_, window, cx| on_reset(window, cx)))
        })
        .child(div().size(px(26.0)).flex_none().rounded(px(6.0)).border_1().border_color(cx.theme().border).bg(swatch))
        .child(text.render(110.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_is_chosen_among_a_menus_lines() {
        let entries = [Entry::new("", "System default"), Entry::new("usb", "USB microphone")];
        assert_eq!(position(&entries, "usb"), Some(IndexPath::new(1)));
        assert_eq!(position(&entries, ""), Some(IndexPath::new(0)));
        assert_eq!(position(&entries, "gone"), None);
    }
}
