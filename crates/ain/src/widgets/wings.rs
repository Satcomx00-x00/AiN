//! The island's wings: while it is open, the room beside it shows the month's calendar and the
//! latest notifications, with no card behind them (drawn in `island/wings.rs`). A setting only: no
//! tab, no glance and no command.

use gpui_kit::{Context, Empty, IntoElement, Render, Window};

use crate::{
    options::{Field, Kind},
    widget::{Meta, Widget, mount},
};

const ICON: &str = r#"<rect x="5.5" y="3" width="5" height="10" rx="1.5"/><path d="M2 5v6M14 5v6"/>"#;

pub const META: Meta = Meta {
    options: &[
        Field::new("calendar", "Month calendar", Kind::Toggle(true)).hint("On the island's left while it is open."),
        Field::new("feed", "Latest notifications", Kind::Toggle(true)).hint("On its right while it is open, with a button to clear them."),
        Field::new(
            "text",
            "Card behind the wings",
            Kind::Choice {
                default: "auto",
                choices: &[("auto", "Dark, following the wallpaper"), ("veil", "Dark, always the same"), ("none", "None: white text on the desktop")],
            },
        )
        .hint("A dark, see-through card behind each wing; following the wallpaper, it is lighter over a dark one and darker over a bright one."),
    ],
    ..Meta::new("wings", "Island wings", "A calendar and the latest notifications beside the open island.", ICON, |cx| mount(cx, |_| Wings))
};

/// Never placed: the layout has nowhere to put a widget without a tab or a glance.
pub struct Wings;

impl Widget for Wings {}

impl Render for Wings {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
