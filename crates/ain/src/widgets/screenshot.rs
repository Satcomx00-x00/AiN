//! Screenshots you can draw on. A tool only: no tab, no glance, just its command.

use ain_core::popup::Surface;
use gpui_kit::{Context, Empty, IntoElement, Render, Window};

use crate::{
    options::{Field, Kind},
    widget::{Command, Meta, Widget, mount},
};

const CAMERA: &str = r#"<path d="M2.5 5.5a1 1 0 0 1 1-1h2l1-1.5h3l1 1.5h2a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1z"/><circle cx="8" cy="8.5" r="2.25"/>"#;

pub const META: Meta = Meta {
    options: &[Field::new("closeAfterCopy", "Close after copying", Kind::Toggle(true))],
    commands: &[Command {
        id: "capture",
        label: "Annotate a screenshot",
        description: "Copy it, or save it as a PNG.",
        // Win+Shift+S belongs to the Windows Snipping Tool.
        shortcut: Some("Super+Alt+KeyS"),
        surface: Surface::Screen,
    }],
    ..Meta::new("screenshot", "Screenshot", "Capture and annotate the screen.", CAMERA, |cx| mount(cx, |_| Screenshot))
};

/// Never placed: the layout has nowhere to put a widget without a tab or a glance.
pub struct Screenshot;

impl Widget for Screenshot {}

impl Render for Screenshot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
