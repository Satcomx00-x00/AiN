//! The overview: one shortcut puts every widget over the whole screen at once, music and volume,
//! the clipboard, quick actions, the month, the notifications, the agent, what was heard, the focus
//! timer, the machine, who has the microphone. A tool only, like the
//! palette: no tab, no glance, just its command (drawn in `surfaces/overview`).

use ain_core::popup::Surface;
use gpui_kit::{Context, Empty, IntoElement, Render, Window};

use crate::{
    options::{Field, Kind},
    widget::{Command, Meta, Widget, mount},
};

const ICON: &str = r#"<rect x="2" y="2.5" width="5" height="11" rx="1.5"/><rect x="9" y="2.5" width="5" height="4.5" rx="1.5"/><rect x="9" y="9" width="5" height="4.5" rx="1.5"/>"#;

pub const META: Meta = Meta {
    options: &[Field::new("animate", "Animate", Kind::Toggle(true))
        .hint("Panels glide in and out. Off, or when the system asks for less motion, they just appear.")],
    commands: &[Command {
        id: "show",
        label: "Overview",
        description: "Every widget over the whole screen. Press it again, or Esc, to go back.",
        shortcut: Some("Super+Alt+KeyO"),
        surface: Surface::Popup,
    }],
    ..Meta::new("overview", "Overview", "Every widget at a glance, over the whole screen.", ICON, |cx| mount(cx, |_| Overview))
};

/// Never placed: the layout has nowhere to put a widget without a tab or a glance.
pub struct Overview;

impl Widget for Overview {}

impl Render for Overview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
