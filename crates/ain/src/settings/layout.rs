//! Settings → Layout: which widgets the island shows at each end of the pill and as tabs, and in
//! which order.

use gpui_kit::{
    Context, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Window,
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder,
    px,
};

use super::controls::{card, note, page, subhead};
use crate::{
    app::{self, Ain},
    config::{self, default_layout},
    ui,
    widget::{self, CATALOGUE, Meta},
};

const UP: &str = r#"<path d="M8 12.5v-9M4.5 7L8 3.5 11.5 7"/>"#;
const DOWN: &str = r#"<path d="M8 3.5v9M4.5 9L8 12.5 11.5 9"/>"#;
const REMOVE: &str = r#"<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>"#;
const ADD: &str = r#"<path d="M8 3.5v9M3.5 8h9"/>"#;

/// One of the layout's lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Left,
    Right,
    Tabs,
}

impl Spot {
    pub const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Tabs];

    pub fn title(self) -> &'static str {
        match self {
            Self::Left => "Left of the pill",
            Self::Right => "Right of the pill",
            Self::Tabs => "Tabs",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Left | Self::Right => "In priority order.",
            Self::Tabs => "When the island opens.",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Tabs => "tabs",
        }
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

/// `list` with the item at `from` moved to index `to` (kept inside the list).
pub fn moved<T: Clone>(list: &[T], from: usize, to: usize) -> Vec<T> {
    let mut next = list.to_vec();
    if from < next.len() {
        let item = next.remove(from);
        next.insert(to.min(next.len()), item);
    }
    next
}

/// The widgets that fit `spot` and aren't in `ids` yet, in the catalogue's order.
pub fn missing(spot: Spot, ids: &[String]) -> Vec<&'static Meta> {
    CATALOGUE.iter().filter(|meta| spot.fits(meta) && !ids.iter().any(|id| id == meta.id)).collect()
}

/// Changes one list of the layout and saves it.
fn change(cx: &mut gpui_kit::App, spot: Spot, edit: impl FnOnce(&[String]) -> Vec<String>) {
    app::save(cx, |settings| {
        let ids = spot.ids_mut(&mut settings.layout);
        *ids = edit(ids);
    });
}

pub struct Layout {
    _settings: Subscription,
}

impl Layout {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { _settings: cx.observe_global::<Ain>(|_, cx| cx.notify()) }
    }

    fn list(&self, spot: Spot, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (border, muted, foreground) = (theme.border, theme.muted_foreground, theme.foreground);
        let ids = spot.ids(&cx.global::<Ain>().settings.layout).clone();
        let last = ids.len().saturating_sub(1);
        let rows = ids.iter().enumerate().map(|(at, id)| {
            let meta = widget::by_id(id);
            let label: SharedString = meta.map_or_else(|| format!("Unknown \"{id}\"").into(), |meta| meta.label.into());
            let act = |name: &'static str, icon: &'static str| {
                Button::new(SharedString::from(format!("{}-{name}-{at}", spot.key())))
                    .ghost()
                    .xsmall()
                    .child(ui::icon(icon).text_color(foreground))
            };
            let gone = id.clone();
            h_flex()
                .items_center()
                .gap_2p5()
                .px_3()
                .py_1p5()
                .when_some((at > 0).then_some(border), |row, border| row.border_t_1().border_color(border))
                .child(ui::icon(meta.map_or(REMOVE, |meta| meta.icon)).text_color(muted))
                .child(div().flex_1().min_w_0().text_sm().child(label))
                .child(
                    act("up", UP).disabled(at == 0).on_click(move |_, _, cx| change(cx, spot, |ids| moved(ids, at, at.saturating_sub(1)))),
                )
                .child(act("down", DOWN).disabled(at == last).on_click(move |_, _, cx| change(cx, spot, |ids| moved(ids, at, at + 1))))
                .child(act("remove", REMOVE).on_click(move |_, _, cx| {
                    change(cx, spot, |ids| ids.iter().filter(|id| **id != gone).cloned().collect());
                }))
        });
        let fresh = missing(spot, &ids);
        let add = h_flex()
            .items_center()
            .flex_wrap()
            .gap_1p5()
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(border)
            .child(div().text_xs().text_color(muted).child(if fresh.is_empty() { "Everything is here" } else { "Add" }))
            .children(fresh.into_iter().map(|meta| {
                Button::new(SharedString::from(format!("{}-add-{}", spot.key(), meta.id)))
                    .outline()
                    .xsmall()
                    .child(h_flex().items_center().gap_1().child(ui::icon(ADD).size(px(11.0)).text_color(muted)).child(meta.label))
                    .on_click(move |_, _, cx| {
                        change(cx, spot, |ids| ids.iter().cloned().chain([meta.id.to_string()]).collect());
                    })
            }));
        v_flex().gap_2().child(h_flex().items_baseline().gap_2().child(subhead(spot.title(), cx)).child(note(spot.hint(), cx))).child(
            card(cx)
                .children(rows)
                .when(ids.is_empty(), |card| card.child(div().px_3().py_2p5().text_sm().text_color(muted).child("Nothing here yet.")))
                .child(add),
        )
    }
}

impl Render for Layout {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_default = cx.global::<Ain>().settings.layout == default_layout();
        page("Layout", "What the island shows, and in which order: use the widgets' arrows. When space runs out, the first ones stay.", cx)
            .children(Spot::ALL.map(|spot| self.list(spot, cx)))
            .child(
                h_flex().justify_end().child(
                    Button::new("restore-layout")
                        .label("Restore default layout")
                        .small()
                        .disabled(is_default)
                        .on_click(|_, _, cx| app::save(cx, |settings| settings.layout = default_layout())),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_an_item_to_a_new_index() {
        assert_eq!(moved(&["a", "b", "c", "d"], 0, 2), ["b", "c", "a", "d"]);
        assert_eq!(moved(&["a", "b", "c", "d"], 3, 0), ["d", "a", "b", "c"]);
        assert_eq!(moved(&["a", "b", "c"], 1, 1), ["a", "b", "c"]);
    }

    #[test]
    fn a_move_stays_inside_the_list() {
        assert_eq!(moved(&["a", "b", "c"], 0, 99), ["b", "c", "a"]);
        assert_eq!(moved(&["a", "b", "c"], 99, 0), ["a", "b", "c"], "nothing there to move");
        assert_eq!(moved::<&str>(&[], 0, 1), [] as [&str; 0]);
    }

    #[test]
    fn offers_only_widgets_that_fit_and_are_not_there_yet() {
        let layout = default_layout();
        for spot in Spot::ALL {
            let ids = spot.ids(&layout);
            let fresh = missing(spot, ids);
            assert!(fresh.iter().all(|meta| spot.fits(meta) && !ids.contains(&meta.id.to_string())), "{}", spot.title());
            assert_eq!(missing(spot, &[]).len(), CATALOGUE.iter().filter(|meta| spot.fits(meta)).count());
        }
        let no_tabs: Vec<String> = Vec::new();
        assert!(missing(Spot::Tabs, &no_tabs).iter().all(|meta| meta.tab));
    }
}
