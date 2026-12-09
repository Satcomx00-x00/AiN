//! Recent copies. Not rebuilt natively yet: a placeholder that only names itself.

use gpui_kit::{Context, IntoElement, ParentElement, Render, Styled, Window, div, px};

use crate::{
    ui::Look,
    widget::{Meta, Widget, mount},
};

pub const META: Meta = Meta {
    tab: true,
    ..Meta::new(
        "clipboard",
        "Clipboard",
        "Recent copies.",
        r#"<rect x="3.5" y="3" width="9" height="11" rx="1.5"/><path d="M6 3V2.5a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1V3"/>"#,
        |cx| mount(cx, |_| Placeholder),
    )
};

pub struct Placeholder;

impl Widget for Placeholder {}

impl Render for Placeholder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().text_size(px(12.0)).text_color(Look::of(cx).muted).child("Clipboard is being rebuilt.")
    }
}
