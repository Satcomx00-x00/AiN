//! What the settings pages are drawn with: a page's frame, groups of rows, and the controls
//! that keep a state of their own (sliders, drop-downs, text boxes) with their subscriptions.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, App, AppContext, Bounds, Context, Div, DragMoveEvent, Empty, Entity, EntityId, FocusHandle, Focusable, FontWeight, Global,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, black, canvas,
    component::{
        ActiveTheme, IndexPath, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        searchable_list::SearchableListItem,
        select::{Select, SelectEvent, SelectState},
        slider::{Slider, SliderEvent, SliderState},
        tooltip::Tooltip,
        v_flex,
    },
    div, linear_color_stop, linear_gradient,
    prelude::FluentBuilder,
    px, relative, transparent_black, white,
};

use crate::{
    config::Range,
    theme::{Hsv, hex_to_hsv, hsv_to_hex, parse_hex, typed_hex},
    ui,
};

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

/// The palette's width, the height of its square, and its hue strip with the thumb on it, in px.
const PALETTE: f32 = 240.0;
const SQUARE: f32 = 140.0;
const STRIP: f32 = 12.0;
const THUMB: f32 = 16.0;
const KNOB: f32 = 14.0;
/// The highest hue the strip gives: 360 would be red again.
const TOP_HUE: f64 = 359.0;
/// How far an arrow key moves the square's knob, and with Shift.
const NUDGE: f64 = 0.02;
const LEAP: f64 = 0.1;
/// The colors the hue strip runs through, end to end.
const HUES: [u32; 7] = [0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff, 0xff0000];

/// Saturation and value where the square is pressed: `at` from its left and top, in a square
/// `size` wide and tall. Outside it, the nearest edge.
pub fn picked(at: (f32, f32), size: (f32, f32)) -> (f64, f64) {
    let part = |at: f32, of: f32| if of > 0.0 { f64::from(at / of).clamp(0.0, 1.0) } else { 0.0 };
    (part(at.0, size.0), 1.0 - part(at.1, size.1))
}

/// The hue where the strip is pressed, `x` from its left: the thumb's center runs from half a
/// thumb inside one end to half a thumb inside the other.
pub fn hue_at(x: f32, width: f32) -> f64 {
    let run = width - THUMB;
    if run <= 0.0 { 0.0 } else { (f64::from((x - THUMB / 2.0) / run).clamp(0.0, 1.0) * TOP_HUE).round() }
}

/// `hsv` once an arrow key moved the square's knob by `step`; `None` for any other key.
pub fn nudged([hue, saturation, value]: Hsv, key: &str, step: f64) -> Option<Hsv> {
    let within = |part: f64| part.clamp(0.0, 1.0);
    match key {
        "left" => Some([hue, within(saturation - step), value]),
        "right" => Some([hue, within(saturation + step), value]),
        "up" => Some([hue, saturation, within(value + step)]),
        "down" => Some([hue, saturation, within(value - step)]),
        _ => None,
    }
}

/// Told every color a picker takes.
type Told = Box<dyn Fn(&str, &mut App)>;

/// What of a palette the pointer holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Square,
    Strip,
}

/// A press on a palette, kept while the pointer moves: which picker's, and what of it.
#[derive(Clone)]
struct Picking {
    picker: EntityId,
    part: Part,
}

impl Render for Picking {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// Any color: its swatch, which opens a palette (a saturation and brightness square over a hue
/// strip), its hex code to type, and a way back to `fallback` when it differs.
pub struct ColorPicker {
    /// As the settings store it.
    color: String,
    /// What the palette shows: kept apart from the color, so a gray keeps the hue it was picked on.
    hsv: Hsv,
    fallback: String,
    /// What the way back is called: "Theme color", "Default".
    reset: &'static str,
    hex: TextBox,
    open: bool,
    /// Where the square and the strip were drawn, for a press on them.
    square: Rc<Cell<Bounds<Pixels>>>,
    strip: Rc<Cell<Bounds<Pixels>>>,
    focus: FocusHandle,
    on_change: Told,
}

impl ColorPicker {
    /// A picker showing `color`; `on_change` gets every color picked, dragged to or typed.
    pub fn new(
        color: &str,
        fallback: &str,
        reset: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_change: impl Fn(&str, &mut App) + 'static,
    ) -> Self {
        let hex = TextBox::line(color, "#rrggbb", false, window, cx, |picker: &mut Self, edit, text, window, cx| {
            // Taken once it reads as a color, without rewriting what is being typed; tidied once the box is left.
            if let Some(color) = typed_hex(text).filter(|color| *color != picker.color) {
                picker.hsv = hex_to_hsv(&color);
                picker.take(color, cx);
            }
            if edit == Edit::Done && text != picker.color {
                picker.hex.set(&picker.color.clone(), window, cx);
            }
        });
        Self {
            color: color.to_string(),
            hsv: hex_to_hsv(color),
            fallback: fallback.to_string(),
            reset,
            hex,
            open: false,
            square: Rc::default(),
            strip: Rc::default(),
            focus: cx.focus_handle(),
            on_change: Box::new(on_change),
        }
    }

    /// Shows `color` and goes back to `fallback`, when the settings changed somewhere else.
    pub fn sync(&mut self, color: &str, fallback: &str, window: &mut Window, cx: &mut Context<Self>) {
        if fallback != self.fallback {
            self.fallback = fallback.to_string();
            cx.notify();
        }
        if color != self.color {
            self.color = color.to_string();
            self.hsv = hex_to_hsv(color);
            self.hex.sync(color, window, cx);
            cx.notify();
        }
    }

    /// `color` is the one picked now: told, unless it already was.
    fn take(&mut self, color: String, cx: &mut Context<Self>) {
        cx.notify();
        if color != self.color {
            self.color = color;
            (self.on_change)(&self.color, cx);
        }
    }

    /// Shows what the palette holds, in the box too.
    fn picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let color = hsv_to_hex(self.hsv);
        self.hex.sync(&color, window, cx);
        self.take(color, cx);
    }

    /// The pointer holds `part` at `at`, in the window.
    fn hold(&mut self, part: Part, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let bounds = if part == Part::Square { self.square.get() } else { self.strip.get() };
        let (x, y) = (f32::from(at.x - bounds.origin.x), f32::from(at.y - bounds.origin.y));
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        match part {
            Part::Square => (self.hsv[1], self.hsv[2]) = picked((x, y), (width, height)),
            Part::Strip => self.hsv[0] = hue_at(x, width),
        }
        self.picked(window, cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let step = if event.keystroke.modifiers.shift { LEAP } else { NUDGE };
        if let Some(next) = nudged(self.hsv, event.keystroke.key.as_str(), step) {
            self.hsv = next;
            self.picked(window, cx);
            cx.stop_propagation();
        }
    }

    /// `element` as something of the palette to press and drag on; `seen` keeps where it is drawn.
    fn held<E: StatefulInteractiveElement + ParentElement>(
        element: E,
        part: Part,
        seen: &Rc<Cell<Bounds<Pixels>>>,
        cx: &mut Context<Self>,
    ) -> E {
        let (seen, picker) = (seen.clone(), cx.entity_id());
        element
            .child(canvas(move |bounds, _, _| seen.set(bounds), |_, (), _, _| {}).absolute().top_0().left_0().size_full())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |picker, event: &MouseDownEvent, window, cx| picker.hold(part, event.position, window, cx)),
            )
            .on_drag(Picking { picker, part }, |picking, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| picking.clone())
            })
            .on_drag_move(cx.listener(move |picker, event: &DragMoveEvent<Picking>, window, cx| {
                // Every palette on the page hears the drag: only the one pressed follows it.
                let picking = event.drag(cx);
                if picking.picker == cx.entity_id() && picking.part == part {
                    picker.hold(part, event.event.position, window, cx);
                }
            }))
    }

    fn palette(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let [hue, saturation, value] = self.hsv;
        let accent = cx.theme().primary;
        let shown = parse_hex(&self.color).map_or(black(), ui::color);
        let pure = parse_hex(&hsv_to_hex([hue, 1.0, 1.0])).map_or(black(), ui::color);
        let ring = |size: f32| div().absolute().size(px(size)).rounded_full().border_2().border_color(white()).shadow_md();
        let knob = ring(KNOB).left(relative(saturation as f32)).top(relative(1.0 - value as f32)).ml(px(-KNOB / 2.0)).mt(px(-KNOB / 2.0));
        let square = div()
            .id("square")
            .relative()
            .w_full()
            .h(px(SQUARE))
            .rounded(px(10.0))
            .bg(linear_gradient(90.0, linear_color_stop(white(), 0.0), linear_color_stop(pure, 1.0)))
            .cursor_crosshair()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(div().absolute().top_0().left_0().size_full().rounded(px(10.0)).bg(linear_gradient(
                0.0,
                linear_color_stop(black(), 0.0),
                linear_color_stop(transparent_black(), 1.0),
            )))
            // The arrow keys move the knob while the square has the keyboard: ringed then, around it.
            .when(self.focus.is_focused(window), |square| {
                let ring = div().absolute().top(px(-4.0)).left(px(-4.0)).right(px(-4.0)).bottom(px(-4.0));
                square.child(ring.rounded(px(14.0)).border_2().border_color(accent))
            });
        let square = Self::held(square, Part::Square, &self.square, cx).child(knob.bg(shown));

        let last = HUES.len() - 2;
        let band = h_flex().w_full().h(px(STRIP)).children(HUES.windows(2).enumerate().map(|(at, pair)| {
            div()
                .flex_1()
                .h_full()
                .bg(linear_gradient(90.0, linear_color_stop(ui::color(pair[0]), 0.0), linear_color_stop(ui::color(pair[1]), 1.0)))
                .when(at == 0, |end| end.rounded_l(px(STRIP / 2.0)))
                .when(at == last, |end| end.rounded_r(px(STRIP / 2.0)))
        }));
        let along = (PALETTE - THUMB) * (hue / TOP_HUE).clamp(0.0, 1.0) as f32;
        let strip = div().id("hue").relative().w_full().h(px(THUMB)).flex().items_center().cursor_pointer().child(band);
        let strip = Self::held(strip, Part::Strip, &self.strip, cx).child(ring(THUMB).top_0().left(px(along)).bg(pure));

        v_flex().w(px(PALETTE)).gap_2p5().child(square).child(strip)
    }
}

impl Render for ColorPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, edge) = (theme.primary, theme.foreground.opacity(0.2));
        let shown = parse_hex(&self.color).map_or(theme.secondary, ui::color);
        let open = self.open;
        // Open, the swatch is ringed; the ring's room is always there, so nothing moves.
        let swatch = div()
            .id("swatch")
            .flex_none()
            .p(px(2.0))
            .rounded(px(10.0))
            .border_2()
            .border_color(if open { accent } else { transparent_black() })
            .cursor_pointer()
            .tooltip(move |window, cx| Tooltip::new(if open { "Close the palette" } else { "Open the palette" }).build(window, cx))
            .on_click(cx.listener(|picker, _, _, cx| {
                picker.open = !picker.open;
                cx.notify();
            }))
            .child(div().w(px(34.0)).h(px(28.0)).rounded(px(8.0)).border_1().border_color(edge).bg(shown));
        let back = (self.color != self.fallback).then(|| {
            Button::new("reset").label(self.reset).small().on_click(cx.listener(|picker, _, window, cx| {
                picker.hsv = hex_to_hsv(&picker.fallback);
                picker.picked(window, cx);
            }))
        });
        let line = h_flex().items_center().gap_1p5().child(swatch).child(self.hex.render(96.0)).children(back);
        v_flex().items_end().gap_2p5().child(line).children(open.then(|| self.palette(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_saturation_and_brightness_where_the_square_is_pressed() {
        let color = |at| {
            let (saturation, value) = picked(at, (100.0, 100.0));
            hsv_to_hex([0.0, saturation, value])
        };
        assert_eq!(color((50.0, 25.0)), "#bf6060");
        assert_eq!(color((100.0, 0.0)), "#ff0000");
        assert_eq!(color((0.0, 0.0)), "#ffffff");
        // A drag that leaves the square stays on its nearest edge.
        assert_eq!(picked((140.0, -30.0), (100.0, 100.0)), (1.0, 1.0));
        assert_eq!(picked((-5.0, 400.0), (100.0, 100.0)), (0.0, 0.0));
        assert_eq!(picked((5.0, 5.0), (0.0, 0.0)), (0.0, 1.0), "a square not drawn yet");
    }

    #[test]
    fn reads_the_hue_under_the_strips_thumb() {
        // The thumb stays whole inside the strip: its center stops half a thumb from each end.
        assert_eq!([hue_at(0.0, 240.0), hue_at(8.0, 240.0), hue_at(232.0, 240.0), hue_at(900.0, 240.0)], [0.0, 0.0, 359.0, 359.0]);
        assert_eq!(hue_at(120.0, 240.0), 180.0);
        assert_eq!(hsv_to_hex([hue_at(8.0 + 224.0 * 120.0 / 359.0, 240.0), 1.0, 1.0]), "#00ff00");
        assert_eq!(hue_at(10.0, 0.0), 0.0);
    }

    #[test]
    fn the_arrow_keys_move_the_squares_knob_further_with_shift() {
        let gray = hex_to_hsv("#808080");
        let up = nudged(gray, "up", LEAP).unwrap();
        assert_eq!(hsv_to_hex(up), "#9a9a9a");
        assert_eq!(hsv_to_hex(nudged(up, "down", LEAP).unwrap()), "#808080");
        let right = nudged(gray, "right", NUDGE).unwrap();
        assert_eq!(hsv_to_hex(nudged(right, "left", NUDGE).unwrap()), "#808080");
        // Never past an edge, and no other key moves it.
        assert_eq!(nudged([0.0, 0.95, 0.05], "right", LEAP), Some([0.0, 1.0, 0.05]));
        assert_eq!(nudged([0.0, 0.95, 0.05], "down", LEAP), Some([0.0, 0.95, 0.0]));
        assert_eq!(nudged(gray, "a", NUDGE), None);
        assert_eq!(nudged(gray, "enter", NUDGE), None);
    }

    #[test]
    fn the_hue_strip_runs_through_the_whole_wheel() {
        for (at, color) in HUES.iter().enumerate() {
            let hue = (at * 60 % 360) as f64;
            assert_eq!(hsv_to_hex([hue, 1.0, 1.0]), format!("#{color:06x}"));
        }
    }

    #[test]
    fn finds_what_is_chosen_among_a_menus_lines() {
        let entries = [Entry::new("", "System default"), Entry::new("usb", "USB microphone")];
        assert_eq!(position(&entries, "usb"), Some(IndexPath::new(1)));
        assert_eq!(position(&entries, ""), Some(IndexPath::new(0)));
        assert_eq!(position(&entries, "gone"), None);
    }
}
