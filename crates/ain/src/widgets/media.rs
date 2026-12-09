//! What is playing, with its controls. Not rebuilt natively yet: a placeholder that only names itself.

use gpui_kit::{Context, IntoElement, ParentElement, Render, Styled, Window, div, px};

use crate::{
    ui::Look,
    widget::{Meta, Widget, mount},
};

pub const META: Meta = Meta {
    tab: true,
    ..Meta::new(
        "media",
        "Now playing",
        "What is playing, with its controls.",
        r#"<path d="M6 12.5V4l7-1.5V11"/><circle cx="4.25" cy="12.5" r="1.75"/><circle cx="11.25" cy="11" r="1.75"/>"#,
        |cx| mount(cx, |_| Placeholder),
    )
};

pub struct Placeholder;

impl Widget for Placeholder {}

impl Render for Placeholder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().text_size(px(12.0)).text_color(Look::of(cx).muted).child("Now playing is being rebuilt.")
    }
}
