//! Settings → Pill: a live preview of the pill to drag widgets onto, each side as an ordered list,
//! the tabs, the widget list, and the selected widget's settings.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
    AnyElement, App, AppContext, Bounds, Context, Div, DragMoveEvent, Entity, FontWeight, Global, InteractiveElement, IntoElement,
    ParentElement, Pixels, Point, Render, SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, Window, canvas,
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        switch::Switch,
        tooltip::Tooltip,
        v_flex,
    },
    div,
    prelude::FluentBuilder,
    px,
};

use super::{
    appearance::STYLES,
    controls::{Number, card, note, page, row, segmented, tile},
    widgets::Options,
};
use crate::{
    app::{self, Ain},
    config::{self, PER_SIDE_RANGE, PillLook, Settings, WIDTH_RANGE, default_layout},
    island::{MAX_TABS, pill as island},
    ui,
    widget::{self, CATALOGUE, Glance, Meta},
};

const GRIP: &str = r#"<circle cx="6" cy="4" r=".9" fill="currentColor"/><circle cx="10" cy="4" r=".9" fill="currentColor"/><circle cx="6" cy="8" r=".9" fill="currentColor"/><circle cx="10" cy="8" r=".9" fill="currentColor"/><circle cx="6" cy="12" r=".9" fill="currentColor"/><circle cx="10" cy="12" r=".9" fill="currentColor"/>"#;
const LEFT: &str = r#"<path d="M12.5 8h-9M7 4.5 3.5 8 7 11.5"/>"#;
const RIGHT: &str = r#"<path d="M3.5 8h9M9 4.5 12.5 8 9 11.5"/>"#;

const SIDES_HELP: &str = "Each side of the pill shows the first widgets of its list. Further down, they wait: one shows when a widget before it has nothing to show.";
const PER_SIDE: &[(&str, &str)] = &[("1", "1"), ("2", "2"), ("3", "3"), ("4", "4")];
const SIDE_CHOICES: &[(&str, &str)] = &[("off", "Off"), ("left", "Left"), ("right", "Right")];

/// A place on the island: an end of the folded pill, or the tabs of the open one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Left,
    Right,
    Tabs,
}

impl Zone {
    /// In Left, Right, Tabs order.
    pub const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Tabs];
    pub const SIDES: [Self; 2] = [Self::Left, Self::Right];

    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Tabs => "Tabs",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Tabs => "tabs",
        }
    }

    fn by_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|zone| zone.key() == key)
    }

    pub fn ids(self, layout: &config::Layout) -> &Vec<String> {
        match self {
            Self::Left => &layout.glance.left,
            Self::Right => &layout.glance.right,
            Self::Tabs => &layout.tabs,
        }
    }

    fn ids_mut(self, layout: &mut config::Layout) -> &mut Vec<String> {
        match self {
            Self::Left => &mut layout.glance.left,
            Self::Right => &mut layout.glance.right,
            Self::Tabs => &mut layout.tabs,
        }
    }

    /// Whether a widget can go here: a glance on the pill, a tab among the tabs.
    pub fn fits(self, meta: &Meta) -> bool {
        match self {
            Self::Left | Self::Right => meta.glance,
            Self::Tabs => meta.tab,
        }
    }
}

/// Where a widget is placed, in Left, Right, Tabs order.
pub fn zones_of(layout: &config::Layout, id: &str) -> Vec<Zone> {
    Zone::ALL.into_iter().filter(|zone| zone.ids(layout).iter().any(|placed| placed == id)).collect()
}

/// The end of the pill a widget is on, if any: a widget is on one end at most.
pub fn side_of(layout: &config::Layout, id: &str) -> Option<Zone> {
    Zone::SIDES.into_iter().find(|side| side.ids(layout).iter().any(|placed| placed == id))
}

/// `layout` without `id` in `zones`.
pub fn removed(layout: &config::Layout, id: &str, zones: &[Zone]) -> config::Layout {
    let mut next = layout.clone();
    for zone in zones {
        zone.ids_mut(&mut next).retain(|placed| placed != id);
    }
    next
}

/// Puts `id` in `to` at `index`. Dragged from another zone it moves there; from the widget list
/// (`from` is `None`) it's added. Either way it leaves the other end, since a widget is on one end at most.
pub fn placed(layout: &config::Layout, id: &str, from: Option<Zone>, to: Zone, index: usize) -> config::Layout {
    let leaving: &[Zone] = match (to, from) {
        (Zone::Tabs, Some(Zone::Left)) => &[Zone::Left, Zone::Tabs],
        (Zone::Tabs, Some(Zone::Right)) => &[Zone::Right, Zone::Tabs],
        (Zone::Tabs, _) => &[Zone::Tabs],
        (_, Some(Zone::Tabs)) => &Zone::ALL,
        _ => &Zone::SIDES,
    };
    let mut next = removed(layout, id, leaving);
    let list = to.ids_mut(&mut next);
    list.insert(index.min(list.len()), id.to_string());
    next
}

/// `ids` with `id` in or out, keeping the order of the rest.
pub fn toggled(ids: &[String], id: &str, on: bool) -> Vec<String> {
    let mut next: Vec<String> = ids.iter().filter(|other| on || *other != id).cloned().collect();
    if on && !next.iter().any(|other| other == id) {
        next.push(id.to_string());
    }
    next
}

/// `list` with the item at `from` moved to index `to` (kept inside the list).
pub fn moved<T: Clone>(list: &[T], from: usize, to: usize) -> Vec<T> {
    let mut next = list.to_vec();
    if from < next.len() {
        let item = next.remove(from);
        next.insert(to.min(next.len()), item);
    }
    next
}

/// Where a drop lands in a zone's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot<'a> {
    Before(&'a str),
    After(&'a str),
    /// The zone's start: it had nothing to land beside.
    Start,
}

/// `layout` once `id`, dragged from `from`, is dropped in `to` at `spot`; `None` when it can't go
/// there. By neighbour rather than by count: the list may hold ids the page doesn't draw.
pub fn dropped(layout: &config::Layout, meta: &Meta, from: Option<Zone>, to: Zone, spot: Spot) -> Option<config::Layout> {
    if !to.fits(meta) || matches!(spot, Spot::Before(id) | Spot::After(id) if id == meta.id) {
        return None;
    }
    let list: Vec<&String> = to.ids(layout).iter().filter(|other| *other != meta.id).collect();
    let at = |neighbour: &str| list.iter().position(|other| *other == neighbour);
    let index = match spot {
        Spot::Before(neighbour) => at(neighbour).unwrap_or(0),
        Spot::After(neighbour) => at(neighbour).map_or(0, |at| at + 1),
        Spot::Start => 0,
    };
    Some(placed(layout, meta.id, from, to, index))
}

/// A widget as a zone draws it: its id, and its box on the page (left, top, width, height).
pub type Drawn = (&'static str, [f32; 4]);

/// Where a drop at `at` lands among the `items` of a zone, in their order: before the first one
/// whose middle the pointer hasn't passed, else after the last, else at the zone's start. A side's
/// list runs `down` the page; the pill and the tabs run across, the tabs on several rows when they
/// must. `dragged` itself is no neighbour to land beside.
pub fn landing(items: &[Drawn], at: (f32, f32), down: bool, dragged: &str) -> Spot<'static> {
    let (x, y) = at;
    let others = || items.iter().filter(|(id, _)| *id != dragged);
    let ahead = |[left, top, width, height]: [f32; 4]| {
        if down { y < top + height / 2.0 } else { y < top || (y <= top + height && x < left + width / 2.0) }
    };
    match others().find(|(_, area)| ahead(*area)) {
        Some(&(id, _)) => Spot::Before(id),
        None => others().next_back().map_or(Spot::Start, |&(id, _)| Spot::After(id)),
    }
}

/// The widgets of a zone the page draws, in order: those the app knows.
pub fn listed(layout: &config::Layout, zone: Zone) -> Vec<&'static Meta> {
    zone.ids(layout).iter().filter_map(|id| widget::by_id(id)).collect()
}

/// The widgets an end of the preview pill shows, as the island would pick them: the first of its
/// list that speak, each with what it could well say, dressed as the user chose.
pub fn previewed(settings: &Settings, side: Zone) -> Vec<(&'static Meta, Glance)> {
    island::samples(side.ids(&settings.layout), settings).into_iter().filter_map(|(id, said)| Some((widget::by_id(id)?, said))).collect()
}

/// The widgets that can be placed somewhere, in the catalogue's order.
pub fn shelf(widgets: &'static [Meta]) -> Vec<&'static Meta> {
    widgets.iter().filter(|meta| meta.glance || meta.tab).collect()
}

/// Where a widget is, in words; "Off" when nowhere.
pub fn places_text(layout: &config::Layout, id: &str) -> String {
    let places: Vec<&str> = zones_of(layout, id).into_iter().map(Zone::name).collect();
    if places.is_empty() { "Off".into() } else { places.join(" · ") }
}

/// What a side's card says of its share of the pill.
pub fn on_pill_text(per_side: u32, placed: usize) -> String {
    format!("{} on the pill", (per_side as usize).min(placed))
}

/// What the page says over the pill as its style draws it, for a style that doesn't show a glance at each end.
pub fn styled_note(style: &str) -> Option<String> {
    let (_, name, _) = STYLES.iter().find(|(id, ..)| *id == style).filter(|(id, ..)| *id != STYLES[0].0 && *id != config::HIDDEN_STYLE)?;
    Some(format!("With the {name} style (Appearance), the pill shows them like this:"))
}

/// Whether the pill dresses a widget's glance with its icon.
pub fn with_icon(look: &PillLook, id: &str) -> bool {
    look.icons.iter().any(|other| other == id)
}

/// What is being dragged: a widget, from the zone it is in or from the widget list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dragged {
    id: &'static str,
    from: Option<Zone>,
}

/// What follows the pointer while a widget is dragged.
struct Ghost(&'static Meta);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        h_flex()
            .items_center()
            .gap_2()
            .px_2p5()
            .py_1p5()
            .rounded(px(8.0))
            .border_1()
            .border_color(theme.primary)
            .bg(theme.popover)
            // It is drawn outside the window's own view: nothing around it gives it a text color.
            .text_color(theme.foreground)
            .text_sm()
            .shadow_md()
            .child(ui::icon(self.0.icon).text_color(theme.foreground))
            .child(self.0.label)
    }
}

/// A place on the page that takes drops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Area {
    /// An end of the preview pill, among what it shows.
    Shown(Zone),
    /// A zone's whole list: a side's card, the tabs.
    List(Zone),
    /// The widget list: out of the zone it came from.
    Shelf,
}

impl Area {
    fn zone(self) -> Option<Zone> {
        match self {
            Self::Shown(zone) | Self::List(zone) => Some(zone),
            Self::Shelf => None,
        }
    }

    /// Whether its widgets run down the page rather than across.
    fn down(self) -> bool {
        matches!(self, Self::List(Zone::Left | Zone::Right))
    }
}

/// Where something was drawn: a place that takes drops, or one of its widgets.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Seen {
    area: Area,
    widget: Option<&'static str>,
    bounds: Bounds<Pixels>,
}

/// The widget whose settings show on the page, kept while the window is open.
#[derive(Default)]
struct Selected(Option<&'static str>);

impl Global for Selected {}

pub struct Pill {
    width: Number,
    /// The selected widget and its options.
    inspected: Option<(&'static str, Entity<Options>)>,
    /// Where the places that take drops, and their widgets, were last drawn.
    seen: Rc<RefCell<Vec<Seen>>>,
    /// The widget being dragged, and where it would land if dropped now.
    lifted: Option<Dragged>,
    over: Option<(Area, Spot<'static>)>,
    _settings: Subscription,
}

impl Pill {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let width = cx.global::<Ain>().settings.general.pill_width;
        let settings = cx.observe_global_in::<Ain>(window, |pill, window, cx| {
            let width = cx.global::<Ain>().settings.general.pill_width;
            pill.width.sync(width as f32, window, cx);
            cx.notify();
        });
        let mut pill = Self {
            width: Number::in_range(WIDTH_RANGE, width, cx, |px, cx| app::save(cx, |s| s.general.pill_width = px)),
            inspected: None,
            seen: Rc::default(),
            lifted: None,
            over: None,
            _settings: settings,
        };
        if let Some(id) = cx.default_global::<Selected>().0 {
            pill.select(id, window, cx);
        }
        pill
    }

    fn selected(&self) -> Option<&'static str> {
        self.inspected.as_ref().map(|(id, _)| *id)
    }

    fn select(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected() == Some(id) {
            return;
        }
        let Some(meta) = widget::by_id(id) else { return };
        self.inspected = Some((id, cx.new(|cx| Options::new(meta, true, window, cx))));
        cx.set_global(Selected(Some(id)));
        cx.notify();
    }

    /// Keeps where `area`, or one of its widgets, is drawn: laid over it, it takes no room and no pointer.
    fn mark(&self, area: Area, widget: Option<&'static str>) -> impl IntoElement + use<> {
        let seen = self.seen.clone();
        canvas(
            move |bounds, _, _| {
                let mut seen = seen.borrow_mut();
                seen.retain(|other| (other.area, other.widget) != (area, widget));
                seen.push(Seen { area, widget, bounds });
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The widgets `area` draws, in order, each with its box on the page.
    fn drawn(&self, area: Area, cx: &App) -> Vec<Drawn> {
        let settings = &cx.global::<Ain>().settings;
        let ids: Vec<&'static str> = match area {
            Area::Shown(side) => previewed(settings, side).into_iter().map(|(meta, _)| meta.id).collect(),
            Area::List(zone) => listed(&settings.layout, zone).into_iter().map(|meta| meta.id).collect(),
            Area::Shelf => Vec::new(),
        };
        let seen = self.seen.borrow();
        let at = |id: &'static str| seen.iter().find(|seen| seen.area == area && seen.widget == Some(id)).map(|seen| seen.bounds);
        let sides = |b: Bounds<Pixels>| [b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from);
        ids.into_iter().filter_map(|id| Some((id, sides(at(id)?)))).collect()
    }

    /// Where the widget `dragged` would land with the pointer at `at`: the place under it that can
    /// take the widget, and the spot there.
    fn aim(&self, dragged: Dragged, at: Point<Pixels>, cx: &App) -> Option<(Area, Spot<'static>)> {
        let meta = widget::by_id(dragged.id)?;
        let area = self.seen.borrow().iter().find(|seen| seen.widget.is_none() && seen.bounds.contains(&at)).map(|seen| seen.area)?;
        if !area.zone().is_none_or(|zone| zone.fits(meta)) {
            return None;
        }
        Some((area, landing(&self.drawn(area, cx), (f32::from(at.x), f32::from(at.y)), area.down(), dragged.id)))
    }

    /// The pointer moved with a widget in hand: the caret goes where it would land.
    fn drag_over(&mut self, event: &DragMoveEvent<Dragged>, _: &mut Window, cx: &mut Context<Self>) {
        let dragged = *event.drag(cx);
        let over = self.aim(dragged, event.event.position, cx);
        if over != self.over || self.lifted != Some(dragged) {
            (self.over, self.lifted) = (over, Some(dragged));
            cx.notify();
        }
    }

    fn drop(&mut self, dragged: Dragged, area: Area, window: &mut Window, cx: &mut Context<Self>) {
        // Where the pointer is now, not where it last moved: a drop needs no move before it.
        let spot = self.aim(dragged, window.mouse_position(), cx).filter(|(aimed, _)| *aimed == area).map(|(_, spot)| spot);
        (self.over, self.lifted) = (None, None);
        cx.notify();
        let Some(meta) = widget::by_id(dragged.id) else { return };
        let layout = &cx.global::<Ain>().settings.layout;
        let next = match area.zone() {
            None => dragged.from.map(|from| removed(layout, meta.id, &[from])),
            Some(zone) => spot.and_then(|spot| dropped(layout, meta, dragged.from, zone, spot)),
        };
        let Some(next) = next else { return };
        if area != Area::Shelf {
            self.select(meta.id, window, cx);
        }
        app::save(cx, |settings| settings.layout = next);
    }

    /// The mark of where a drop would land, when that is in `area` beside `widget`: laid over the
    /// widget's edge, in the gap to its neighbour, so nothing moves under the pointer. For `None`,
    /// the mark of a place that has no widget to land beside.
    fn caret(&self, area: Area, widget: Option<&'static str>, cx: &App) -> Option<Div> {
        let (_, spot) = self.over.filter(|(over, _)| *over == area)?;
        let (down, caret) = (area.down(), div().rounded(px(2.0)).bg(cx.theme().primary));
        // Across, it stands in the gap beside the widget; down a list, it lies on the line between two rows.
        let beside = |caret: Div| {
            if down { caret.absolute().left_3().right_3().h(px(3.0)) } else { caret.absolute().top_0p5().bottom_0p5().w(px(3.0)) }
        };
        match (spot, widget) {
            (Spot::Start, None) => Some(if down { caret.flex_none().h(px(3.0)).mx_3() } else { caret.flex_none().w(px(3.0)).h(px(20.0)) }),
            (Spot::Before(before), Some(widget)) if before == widget => {
                Some(if down { beside(caret).top(px(-1.5)) } else { beside(caret).left(px(-3.5)) })
            }
            (Spot::After(after), Some(widget)) if after == widget => {
                Some(if down { beside(caret).bottom(px(-1.5)) } else { beside(caret).right(px(-3.5)) })
            }
            _ => None,
        }
    }

    /// Whether `widget`, as `zone` draws it, is the one in hand.
    fn is_lifted(&self, widget: &str, zone: Option<Zone>) -> bool {
        self.lifted.is_some_and(|lifted| lifted.id == widget && lifted.from == zone)
    }

    /// Makes `element` something to drag: a press without moving selects it.
    fn draggable(&self, element: Stateful<Div>, meta: &'static Meta, from: Option<Zone>, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = meta.id;
        element
            .cursor_grab()
            .on_click(cx.listener(move |pill, _, window, cx| pill.select(id, window, cx)))
            .on_drag(Dragged { id, from }, move |_, _, _, cx| cx.new(|_| Ghost(meta)))
    }

    /// Makes `element` a place to drop on, lit while something is dragged over it.
    fn target<E: InteractiveElement + Styled + ParentElement>(&self, element: E, area: Area, cx: &mut Context<Self>) -> E {
        let lit = cx.theme().primary.opacity(0.12);
        element
            .child(self.mark(area, None))
            .drag_over::<Dragged>(move |style, _, _, _| style.bg(lit))
            .on_drop(cx.listener(move |pill, dragged: &Dragged, window, cx| pill.drop(*dragged, area, window, cx)))
    }

    /// A widget on the preview pill, drawn as the island draws it.
    fn chip(&self, meta: &'static Meta, glance: &Glance, side: Zone, cx: &mut Context<Self>) -> AnyElement {
        let ain = cx.global::<Ain>();
        let look = island::Look::new(ain.palette, None, 1.0);
        let selected = self.selected() == Some(meta.id);
        let lit = ui::faded(ain.palette.accent, 0.28);
        let chip = h_flex()
            .id(SharedString::from(format!("chip-{}", meta.id)))
            .flex_none()
            .items_center()
            .px_1p5()
            .h(px(24.0))
            .rounded(px(7.0))
            .relative()
            .text_size(px(13.0 * look.text))
            .font_weight(FontWeight::SEMIBOLD)
            .when(selected, |chip| chip.bg(lit))
            .when(self.is_lifted(meta.id, Some(side)), |chip| chip.opacity(0.3))
            .child(island::glance(Some(glance), &look))
            .child(self.mark(Area::Shown(side), Some(meta.id)))
            .children(self.caret(Area::Shown(side), Some(meta.id), cx))
            .tooltip(move |window, cx| Tooltip::new(meta.label).build(window, cx));
        self.draggable(chip, meta, Some(side), cx).into_any_element()
    }

    /// The preview: the pill at its width, with what each end shows now.
    fn stage(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let settings = cx.global::<Ain>().settings.clone();
        let look = ui::Look::of(cx);
        let (border, backdrop) = (cx.theme().border, cx.theme().secondary.opacity(0.5));
        let end = |pill: &Self, side: Zone, cx: &mut Context<Self>| {
            let area = Area::Shown(side);
            let shown = previewed(&settings, side);
            let chips: Vec<AnyElement> = shown.iter().map(|(meta, said)| pill.chip(meta, said, side, cx)).collect();
            let end = h_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .relative()
                .items_center()
                .gap_1()
                .px_1p5()
                .overflow_hidden()
                .when(side == Zone::Right, |end| end.justify_end())
                .when(shown.is_empty(), |end| end.child(div().px_1().text_xs().text_color(look.muted).child(side.name())))
                .children(chips)
                .children(pill.caret(area, None, cx));
            pill.target(end, area, cx)
        };
        let height = 34.0;
        let curve = height / 2.0 * settings.general.pill_curve as f32 / 100.0;
        let pill = h_flex()
            .w(px(settings.general.pill_width as f32))
            .max_w_full()
            .h(px(height))
            .rounded_b(px(curve))
            .bg(ui::color(look.palette.bg))
            .border_1()
            .border_color(border)
            .overflow_hidden()
            .child(end(self, Zone::Left, cx))
            .child(end(self, Zone::Right, cx));
        let per_side = settings.pill.per_side.to_string();
        let sides = segmented("per-side", PER_SIDE, &per_side, cx, |_, value, _, cx| {
            if let Some(count) = value.parse::<u32>().ok().filter(|count| (PER_SIDE_RANGE.min..=PER_SIDE_RANGE.max).contains(count)) {
                app::save(cx, |settings| settings.pill.per_side = count);
            }
        });
        // A style that doesn't show both ends draws the same widgets its own way: shown as it is.
        let styled = styled_note(&settings.general.style).map(|says| {
            v_flex()
                .items_center()
                .gap_2()
                .px_4()
                .py_3()
                .border_t_1()
                .border_color(border)
                .child(note(says, cx))
                .child(island::preview(&settings, cx.global::<Ain>().palette))
        });
        card(cx)
            .child(h_flex().justify_center().px_4().pb_6().bg(backdrop).child(pill))
            .children(styled)
            .child(div().border_t_1().border_color(border).child(row("Width", "", self.width.render("px", cx), cx)))
            .child(div().border_t_1().border_color(border).child(row(
                "Per side",
                "How many each side shows at once; the rest wait their turn.",
                sides,
                cx,
            )))
    }

    /// A card's title with what it says beside it.
    fn head(title: impl Into<SharedString>, hint: impl Into<SharedString>, cx: &App) -> Div {
        h_flex()
            .items_baseline()
            .justify_between()
            .gap_3()
            .px_4()
            .py_2p5()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title.into()))
            .child(note(hint, cx))
    }

    /// What an empty zone says.
    fn empty(cx: &App) -> Div {
        div().px_4().py_3().text_sm().text_color(cx.theme().muted_foreground).child("Drag a widget here")
    }

    /// One side of the pill, as an ordered list: its place in the order, what it is, and whether
    /// the pill shows it now.
    fn side(&self, side: Zone, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let settings = &cx.global::<Ain>().settings;
        let (per_side, placed) = (settings.pill.per_side as usize, listed(&settings.layout, side));
        let hint = on_pill_text(settings.pill.per_side, side.ids(&settings.layout).len());
        let theme = cx.theme();
        let (border, muted, foreground, lit) = (theme.border, theme.muted_foreground, theme.foreground, theme.secondary);
        let many = placed.len() > per_side;
        let area = Area::List(side);
        let empty = placed.is_empty();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (at, meta) in placed.into_iter().enumerate() {
            // Where the pill's share ends: the rest show only when one before them has nothing to show.
            if many && at == per_side {
                rows.push(
                    div().px_4().py_1().text_xs().text_color(muted).bg(lit.opacity(0.5)).child("Waiting their turn").into_any_element(),
                );
            }
            let waiting = at >= per_side;
            let row = h_flex()
                .id(SharedString::from(format!("side-{}-{}", side.key(), meta.id)))
                .items_center()
                .gap_2p5()
                .px_3()
                .py_1p5()
                .relative()
                .when(self.selected() == Some(meta.id), |row| row.bg(lit))
                .when(waiting, |row| row.opacity(0.6))
                .when(self.is_lifted(meta.id, Some(side)), |row| row.opacity(0.3))
                .child(ui::icon(GRIP).text_color(muted))
                .child(div().w(px(14.0)).flex_none().text_xs().text_color(muted).child((at + 1).to_string()))
                .child(ui::icon(meta.icon).text_color(foreground))
                .child(div().flex_1().min_w_0().truncate().text_sm().child(meta.label))
                .child(self.mark(area, Some(meta.id)))
                .children(self.caret(area, Some(meta.id), cx));
            rows.push(self.draggable(row, meta, Some(side), cx).into_any_element());
        }
        rows.extend(self.caret(area, None, cx).map(IntoElement::into_any_element));
        let list = v_flex().relative().min_h(px(44.0)).pt_0p5().pb_2().when(empty, |list| list.child(Self::empty(cx))).children(rows);
        card(cx)
            .flex_1()
            .min_w_0()
            .child(Self::head(format!("{} side", side.name()), hint, cx))
            .child(self.target(list, area, cx).border_t_1().border_color(border))
    }

    /// The tabs of the open island, in order.
    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let placed = listed(&cx.global::<Ain>().settings.layout, Zone::Tabs);
        let theme = cx.theme();
        let (border, muted, lit, accent) = (theme.border, theme.muted_foreground, theme.secondary, theme.primary);
        let area = Area::List(Zone::Tabs);
        let empty = placed.is_empty();
        let mut tabs: Vec<AnyElement> = Vec::new();
        for (at, meta) in placed.into_iter().enumerate() {
            // Past the bar's limit, behind the island's More tab: marked where it starts, and dimmed.
            let spare = at >= MAX_TABS;
            if at == MAX_TABS {
                tabs.push(div().px_1().text_color(muted).child("⋯").into_any_element());
            }
            let label = if spare { format!("{} (under More)", meta.label) } else { meta.label.to_string() };
            let tab = div()
                .id(SharedString::from(format!("tab-{}", meta.id)))
                .relative()
                .when(spare, |tab| tab.opacity(0.55))
                .when(self.is_lifted(meta.id, Some(Zone::Tabs)), |tab| tab.opacity(0.3))
                .child(tile(meta.icon, cx).when(self.selected() == Some(meta.id), |tile| tile.bg(lit).border_1().border_color(accent)))
                .child(self.mark(area, Some(meta.id)))
                .children(self.caret(area, Some(meta.id), cx))
                .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx));
            tabs.push(self.draggable(tab, meta, Some(Zone::Tabs), cx).into_any_element());
        }
        tabs.extend(self.caret(area, None, cx).map(IntoElement::into_any_element));
        let hint = format!("When the island opens. The bar holds {MAX_TABS}; the rest go under ⋯ More.");
        let bar = h_flex()
            .relative()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .min_h(px(52.0))
            .px_3()
            .py_2p5()
            .when(empty, |bar| bar.child(Self::empty(cx)))
            .children(tabs);
        card(cx).child(Self::head("Tabs", hint, cx)).child(self.target(bar, area, cx).border_t_1().border_color(border))
    }

    /// Every widget that can be placed: drag one from here, drop one here to take it away.
    fn shelf(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let layout = cx.global::<Ain>().settings.layout.clone();
        let theme = cx.theme();
        let (border, muted, foreground, lit, hover) =
            (theme.border, theme.muted_foreground, theme.foreground, theme.secondary, theme.secondary.opacity(0.5));
        let rows: Vec<AnyElement> = shelf(CATALOGUE)
            .into_iter()
            .map(|meta| {
                let selected = self.selected() == Some(meta.id);
                let row = h_flex()
                    .id(SharedString::from(format!("shelf-{}", meta.id)))
                    .items_center()
                    .gap_2p5()
                    .px_3()
                    .py_1p5()
                    .when(selected, |row| row.bg(lit))
                    .when(!selected, |row| row.hover(move |row| row.bg(hover)))
                    .when(self.is_lifted(meta.id, None), |row| row.opacity(0.3))
                    .child(ui::icon(GRIP).text_color(muted))
                    .child(ui::icon(meta.icon).text_color(foreground))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().truncate().child(meta.label))
                            .child(div().text_xs().text_color(muted).child(places_text(&layout, meta.id))),
                    );
                self.draggable(row, meta, None, cx).into_any_element()
            })
            .collect();
        let remove = div()
            .mx_3()
            .mb_2()
            .px_3()
            .py_2()
            .rounded(px(8.0))
            .border_1()
            .border_dashed()
            .border_color(border)
            .text_xs()
            .text_color(muted)
            .child("Drop here to remove");
        let shelf =
            card(cx).relative().flex_1().min_w_0().child(Self::head("Widgets", "", cx)).child(remove).child(v_flex().pb_2().children(rows));
        self.target(shelf, Area::Shelf, cx)
    }

    /// The selected widget's settings: where it goes, how it looks there, and its options.
    fn inspector(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let Some((meta, options)) = self.inspected.as_ref().and_then(|(id, options)| Some((widget::by_id(id)?, options.clone()))) else {
            return card(cx).flex_1().min_w_0().child(div().px_4().py_3().text_sm().text_color(muted).child("Select a widget."));
        };
        let settings = cx.global::<Ain>().settings.clone();
        let (layout, look, id) = (&settings.layout, &settings.pill, meta.id);
        let border = cx.theme().border;
        let side = side_of(layout, id);
        let mut rows: Vec<AnyElement> = Vec::new();
        if meta.glance {
            let chosen = side.map_or("off", Zone::key);
            let pick = segmented("side", SIDE_CHOICES, chosen, cx, move |_, value, _, cx| {
                app::save(cx, |settings| {
                    let layout = &settings.layout;
                    let on = side_of(layout, id);
                    settings.layout = match Zone::by_key(value) {
                        Some(to) if on == Some(to) => return,
                        Some(to) => placed(layout, id, on, to, to.ids(layout).len()),
                        None => removed(layout, id, &Zone::SIDES),
                    };
                });
            });
            rows.push(row("Side", "", pick, cx));
        }
        if let Some(side) = side {
            let list = side.ids(layout);
            let at = list.iter().position(|other| other == id).unwrap_or(0);
            let step = |name: &'static str, icon: &'static str, tip: &'static str, to: Option<usize>, cx: &App| {
                Button::new(name)
                    .small()
                    .tooltip(tip)
                    .disabled(to.is_none())
                    .child(ui::icon(icon).text_color(cx.theme().foreground))
                    .on_click(move |_, _, cx| {
                        let Some(to) = to else { return };
                        app::save(cx, |settings| {
                            let list = side.ids_mut(&mut settings.layout);
                            *list = moved(list, at, to);
                        });
                    })
            };
            let order = h_flex().gap_1().child(step("move-left", LEFT, "Move left", at.checked_sub(1), cx)).child(step(
                "move-right",
                RIGHT,
                "Move right",
                (at + 1 < list.len()).then_some(at + 1),
                cx,
            ));
            let waits = if at >= look.per_side as usize { "Waits for the ones before it." } else { "" };
            rows.push(row("Position", waits, order, cx));
            let icon = Switch::new("pill-icon").checked(with_icon(look, id)).on_click(move |on: &bool, _, cx| {
                let on = *on;
                app::save(cx, |settings| settings.pill.icons = toggled(&settings.pill.icons, id, on));
            });
            rows.push(row("Icon", "", icon, cx));
            let idle = Switch::new("pill-idle").checked(look.idle.iter().any(|other| other == id)).on_click(move |on: &bool, _, cx| {
                let on = *on;
                app::save(cx, |settings| settings.pill.idle = toggled(&settings.pill.idle, id, on));
            });
            rows.push(row("When idle", "Keeps its icon on the pill, dimmed.", idle, cx));
        }
        if meta.tab {
            let in_tabs = Switch::new("in-tabs").checked(layout.tabs.iter().any(|other| other == id)).on_click(move |on: &bool, _, cx| {
                let on = *on;
                app::save(cx, |settings| {
                    let layout = &settings.layout;
                    settings.layout =
                        if on { placed(layout, id, None, Zone::Tabs, layout.tabs.len()) } else { removed(layout, id, &[Zone::Tabs]) };
                });
            });
            rows.push(row("In the tabs", "", in_tabs, cx));
        }
        let head = h_flex()
            .items_center()
            .gap_2p5()
            .px_4()
            .py_2p5()
            .child(ui::icon(meta.icon).text_color(cx.theme().foreground))
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(meta.label));
        let all = Button::new("all-options")
            .label("All options")
            .link()
            .small()
            .on_click(move |_, _, cx| super::go(cx, &format!("widgets:{id}")));
        v_flex()
            .flex_1()
            .min_w_0()
            .gap_3()
            .child(card(cx).child(head).children(rows.into_iter().map(|row| div().border_t_1().border_color(border).child(row))))
            .child(options)
            .child(h_flex().justify_end().child(all))
    }
}

impl Render for Pill {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Dropped anywhere, or let go of: nothing is in hand any more.
        if !cx.has_active_drag() {
            (self.over, self.lifted) = (None, None);
        }
        self.seen.borrow_mut().clear();
        let settings = &cx.global::<Ain>().settings;
        let is_default = settings.layout == default_layout() && settings.pill == PillLook::default();
        let restore = Button::new("restore-layout").label("Restore default layout").small().disabled(is_default).on_click(|_, _, cx| {
            app::save(cx, |settings| {
                settings.layout = default_layout();
                settings.pill = PillLook::default();
            });
        });
        page("Pill", "Drag widgets into a side of the pill or the tabs, or select one to set it up.", cx)
            .on_drag_move(cx.listener(Self::drag_over))
            .child(h_flex().justify_end().child(restore))
            .child(self.stage(cx))
            .child(
                v_flex()
                    .gap_2()
                    .child(note(SIDES_HELP, cx))
                    .child(h_flex().items_start().gap_4().child(self.side(Zone::Left, cx)).child(self.side(Zone::Right, cx))),
            )
            .child(self.tabs(cx))
            .child(h_flex().items_start().gap_4().child(self.shelf(cx)).child(self.inspector(cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Glances;

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    fn layout() -> config::Layout {
        config::Layout { glance: Glances { left: ids(&["clock"]), right: ids(&["media", "stats"]) }, tabs: ids(&["media", "clock"]) }
    }

    fn meta(id: &str) -> &'static Meta {
        widget::by_id(id).unwrap_or_else(|| panic!("no widget {id}"))
    }

    #[test]
    fn says_where_a_widget_is() {
        assert_eq!(zones_of(&layout(), "media"), [Zone::Right, Zone::Tabs]);
        assert_eq!(side_of(&layout(), "clock"), Some(Zone::Left));
        assert_eq!(side_of(&layout(), "timer"), None);
        assert_eq!(places_text(&layout(), "media"), "Right · Tabs");
        assert_eq!(places_text(&layout(), "timer"), "Off");
    }

    #[test]
    fn adds_a_widget_from_the_list_at_the_spot_it_is_dropped() {
        assert_eq!(placed(&layout(), "timer", None, Zone::Right, 1).glance.right, ["media", "timer", "stats"]);
        assert_eq!(placed(&layout(), "timer", None, Zone::Tabs, 99).tabs, ["media", "clock", "timer"]);
    }

    #[test]
    fn moves_a_widget_from_one_end_to_the_other_keeping_its_tab() {
        let next = placed(&layout(), "clock", Some(Zone::Left), Zone::Right, 0);
        assert!(next.glance.left.is_empty());
        assert_eq!(next.glance.right, ["clock", "media", "stats"]);
        assert_eq!(next.tabs, ["media", "clock"]);
    }

    #[test]
    fn keeps_a_widget_on_one_end_only_even_when_added_from_the_list() {
        let next = placed(&layout(), "stats", None, Zone::Left, 0);
        assert_eq!((next.glance.left, next.glance.right), (ids(&["stats", "clock"]), ids(&["media"])));
    }

    #[test]
    fn reorders_the_tabs_and_moves_a_glance_into_them() {
        assert_eq!(placed(&layout(), "clock", Some(Zone::Tabs), Zone::Tabs, 0).tabs, ["clock", "media"]);
        let next = placed(&layout(), "clock", Some(Zone::Left), Zone::Tabs, 0);
        assert_eq!(
            next,
            config::Layout { glance: Glances { left: vec![], right: ids(&["media", "stats"]) }, tabs: ids(&["clock", "media"]) }
        );
    }

    #[test]
    fn moves_a_tab_onto_the_pill_and_reorders_within_a_spot() {
        let from_tabs = placed(&layout(), "media", Some(Zone::Tabs), Zone::Left, 1);
        assert_eq!(
            (from_tabs.glance.left, from_tabs.glance.right, from_tabs.tabs),
            (ids(&["clock", "media"]), ids(&["stats"]), ids(&["clock"]))
        );
        assert_eq!(placed(&layout(), "stats", Some(Zone::Right), Zone::Right, 0).glance.right, ["stats", "media"]);
    }

    #[test]
    fn removes_a_widget_from_a_spot_and_toggles_it_in_a_list() {
        let next = removed(&layout(), "media", &[Zone::Right]);
        assert_eq!(
            next,
            config::Layout { glance: Glances { left: ids(&["clock"]), right: ids(&["stats"]) }, tabs: ids(&["media", "clock"]) }
        );
        assert_eq!(toggled(&ids(&["a"]), "b", true), ["a", "b"]);
        assert_eq!(toggled(&ids(&["a", "b"]), "a", true), ["a", "b"]);
        assert_eq!(toggled(&ids(&["a", "b"]), "a", false), ["b"]);
    }

    #[test]
    fn moves_an_item_to_a_new_index_inside_the_list() {
        assert_eq!(moved(&["a", "b", "c", "d"], 0, 2), ["b", "c", "a", "d"]);
        assert_eq!(moved(&["a", "b", "c", "d"], 3, 0), ["d", "a", "b", "c"]);
        assert_eq!(moved(&["a", "b", "c"], 1, 1), ["a", "b", "c"]);
        assert_eq!(moved(&["a", "b", "c"], 0, 99), ["b", "c", "a"]);
        assert_eq!(moved(&["a", "b", "c"], 99, 0), ["a", "b", "c"], "nothing there to move");
        assert_eq!(moved::<&str>(&[], 0, 1), [] as [&str; 0]);
    }

    #[test]
    fn a_drop_lands_beside_the_neighbour_it_was_dropped_on_whatever_the_list_holds() {
        // "gone" is an id the page doesn't draw: counting drawn items would land one off.
        let layout = config::Layout {
            glance: Glances { left: ids(&["clock"]), right: ids(&["gone", "media", "stats"]) },
            tabs: ids(&["media", "clock"]),
        };
        let drop = |id: &str, from, to, spot| dropped(&layout, meta(id), from, to, spot);
        assert_eq!(drop("timer", None, Zone::Right, Spot::Before("stats")).unwrap().glance.right, ["gone", "media", "timer", "stats"]);
        assert_eq!(drop("timer", None, Zone::Right, Spot::After("media")).unwrap().glance.right, ["gone", "media", "timer", "stats"]);
        assert_eq!(drop("timer", None, Zone::Left, Spot::Start).unwrap().glance.left, ["timer", "clock"]);
        // Within its own list, the neighbours are counted without it.
        assert_eq!(drop("stats", Some(Zone::Right), Zone::Right, Spot::Before("media")).unwrap().glance.right, ["gone", "stats", "media"]);
        assert_eq!(drop("media", Some(Zone::Right), Zone::Right, Spot::After("stats")).unwrap().glance.right, ["gone", "stats", "media"]);
        // From one end to the other: it leaves the first.
        let across = drop("clock", Some(Zone::Left), Zone::Right, Spot::Before("media")).unwrap();
        assert_eq!((across.glance.left, across.glance.right), (vec![], ids(&["gone", "clock", "media", "stats"])));
    }

    #[test]
    fn a_drop_lands_before_or_after_a_widget_by_the_middle_of_it() {
        // Two chips on an end of the pill, side by side.
        let pill: [Drawn; 2] = [("clock", [100.0, 10.0, 60.0, 24.0]), ("stats", [164.0, 10.0, 40.0, 24.0])];
        let across = |x: f32, dragged: &str| landing(&pill, (x, 20.0), false, dragged);
        assert_eq!(across(110.0, "timer"), Spot::Before("clock"));
        assert_eq!(across(129.0, "timer"), Spot::Before("clock"));
        assert_eq!(across(131.0, "timer"), Spot::Before("stats"));
        assert_eq!(across(183.0, "timer"), Spot::Before("stats"));
        assert_eq!(across(185.0, "timer"), Spot::After("stats"));
        assert_eq!(across(20.0, "timer"), Spot::Before("clock"), "left of them all");
        assert_eq!(across(900.0, "timer"), Spot::After("stats"), "in the end's empty room");
        // The widget in hand is no neighbour of itself.
        assert_eq!(across(110.0, "clock"), Spot::Before("stats"));
        assert_eq!(across(900.0, "stats"), Spot::After("clock"));
        assert_eq!(landing(&pill[..1], (110.0, 20.0), false, "clock"), Spot::Start);
        assert_eq!(landing(&[], (110.0, 20.0), false, "timer"), Spot::Start, "an end that shows nothing");
    }

    #[test]
    fn a_sides_list_runs_down_the_page_and_the_tabs_wrap_onto_rows() {
        let list: [Drawn; 3] =
            [("clock", [0.0, 100.0, 300.0, 30.0]), ("stats", [0.0, 130.0, 300.0, 30.0]), ("media", [0.0, 160.0, 300.0, 30.0])];
        let down = |y: f32| landing(&list, (250.0, y), true, "timer");
        assert_eq!(
            [down(90.0), down(114.0), down(116.0), down(150.0), down(176.0)],
            [Spot::Before("clock"), Spot::Before("clock"), Spot::Before("stats"), Spot::Before("media"), Spot::After("media")]
        );
        // Two rows of tabs: the pointer's row is the one that counts.
        let tabs: [Drawn; 4] = [
            ("a", [0.0, 0.0, 30.0, 30.0]),
            ("b", [36.0, 0.0, 30.0, 30.0]),
            ("c", [0.0, 36.0, 30.0, 30.0]),
            ("d", [36.0, 36.0, 30.0, 30.0]),
        ];
        let across = |x: f32, y: f32| landing(&tabs, (x, y), false, "timer");
        assert_eq!(across(40.0, 10.0), Spot::Before("b"));
        assert_eq!(across(200.0, 10.0), Spot::Before("c"), "past the end of the first row");
        assert_eq!(across(5.0, 50.0), Spot::Before("c"));
        assert_eq!(across(60.0, 50.0), Spot::After("d"));
        assert_eq!(across(5.0, 33.0), Spot::Before("c"), "between the rows");
    }

    #[test]
    fn a_drop_into_a_list_lands_behind_what_it_draws_and_on_an_empty_end_at_its_start() {
        // "gone" is an id the page doesn't draw: the last drawn widget is the neighbour.
        let layout = config::Layout { glance: Glances { left: ids(&["clock", "gone"]), right: ids(&["gone"]) }, tabs: vec![] };
        let list: [Drawn; 1] = [("clock", [0.0, 100.0, 300.0, 30.0])];
        let spot = landing(&list, (10.0, 400.0), true, "stats");
        assert_eq!(dropped(&layout, meta("stats"), None, Zone::Left, spot).unwrap().glance.left, ["clock", "stats", "gone"]);
        let spot = landing(&[], (10.0, 10.0), false, "stats");
        assert_eq!(dropped(&layout, meta("stats"), None, Zone::Right, spot).unwrap().glance.right, ["stats", "gone"]);
    }

    #[test]
    fn only_a_sides_list_runs_down_and_the_widget_list_is_no_zone() {
        assert!(Area::List(Zone::Left).down() && Area::List(Zone::Right).down());
        assert!(!Area::List(Zone::Tabs).down() && !Area::Shown(Zone::Left).down() && !Area::Shelf.down());
        assert_eq!(
            [Area::Shown(Zone::Right).zone(), Area::List(Zone::Tabs).zone(), Area::Shelf.zone()],
            [Some(Zone::Right), Some(Zone::Tabs), None]
        );
    }

    #[test]
    fn a_drop_on_itself_or_where_the_widget_cannot_go_changes_nothing() {
        let layout = layout();
        assert_eq!(dropped(&layout, meta("media"), Some(Zone::Right), Zone::Right, Spot::Before("media")), None);
        let tab_only = CATALOGUE.iter().find(|meta| meta.tab && !meta.glance);
        if let Some(tab_only) = tab_only {
            assert_eq!(dropped(&layout, tab_only, None, Zone::Left, Spot::Start), None, "{} has no glance", tab_only.id);
            assert!(dropped(&layout, tab_only, None, Zone::Tabs, Spot::Start).is_some());
        }
        let glance_only = CATALOGUE.iter().find(|meta| meta.glance && !meta.tab);
        if let Some(glance_only) = glance_only {
            assert_eq!(dropped(&layout, glance_only, None, Zone::Tabs, Spot::Start), None, "{} has no tab", glance_only.id);
        }
    }

    #[test]
    fn previews_the_first_of_each_side_and_lists_what_it_knows() {
        let layout = config::Layout {
            glance: Glances { left: ids(&["clock", "gone"]), right: ids(&["media", "stats", "gone"]) },
            tabs: ids(&["media", "clock", "gone"]),
        };
        let mut settings = Settings { layout, ..Settings::default() };
        let shown = |settings: &Settings, side| previewed(settings, side).into_iter().map(|(meta, _)| meta.id).collect::<Vec<_>>();
        let known = |metas: Vec<&'static Meta>| metas.into_iter().map(|meta| meta.id).collect::<Vec<_>>();
        assert_eq!((shown(&settings, Zone::Left), shown(&settings, Zone::Right)), (vec!["clock"], vec!["media"]));
        settings.pill.per_side = 4;
        assert_eq!(shown(&settings, Zone::Right), ["media", "stats"]);
        assert_eq!(known(listed(&settings.layout, Zone::Right)), ["media", "stats"]);
        assert_eq!(known(listed(&settings.layout, Zone::Tabs)), ["media", "clock"]);
    }

    #[test]
    fn the_preview_shows_what_a_widget_could_say_with_its_icon_when_dressed() {
        let mut settings = Settings::default();
        settings.layout.glance.right = ids(&["media"]);
        let said = |settings: &Settings| previewed(settings, Zone::Right).into_iter().map(|(_, said)| said).next();
        let media = meta("media");
        assert_eq!(said(&settings), Some(island::sample(media, &settings)));
        settings.pill.icons = ids(&["media"]);
        assert_eq!(said(&settings), Some(Glance { icon: Some(media.icon), ..island::sample(media, &settings) }));
        assert!(with_icon(&settings.pill, "media") && !with_icon(&settings.pill, "clock") && !with_icon(&PillLook::default(), "media"));
    }

    #[test]
    fn a_style_without_both_ends_gets_its_own_preview() {
        assert_eq!(styled_note("pill"), None);
        assert_eq!(styled_note(config::HIDDEN_STYLE), None);
        assert_eq!(styled_note("solo").as_deref(), Some("With the Solo style (Appearance), the pill shows them like this:"));
        assert_eq!(styled_note("no-such-style"), None);
    }

    #[test]
    fn says_how_many_of_a_side_the_pill_shows() {
        assert_eq!(on_pill_text(1, 3), "1 on the pill");
        assert_eq!(on_pill_text(4, 2), "2 on the pill");
        assert_eq!(on_pill_text(2, 0), "0 on the pill");
    }

    #[test]
    fn the_widget_list_holds_what_can_be_placed() {
        let shelf = shelf(CATALOGUE);
        assert!(shelf.iter().all(|meta| meta.glance || meta.tab));
        assert_eq!(shelf.len(), CATALOGUE.iter().filter(|meta| meta.glance || meta.tab).count());
        assert!(shelf.iter().any(|meta| meta.id == "clock"));
    }

    #[test]
    fn the_side_picker_offers_every_count_the_settings_keep() {
        let counts: Vec<u32> = PER_SIDE.iter().filter_map(|(value, _)| value.parse().ok()).collect();
        assert_eq!(counts, (PER_SIDE_RANGE.min..=PER_SIDE_RANGE.max).collect::<Vec<_>>());
        assert_eq!(SIDE_CHOICES.iter().filter_map(|(key, _)| Zone::by_key(key)).collect::<Vec<_>>(), Zone::SIDES);
    }
}
