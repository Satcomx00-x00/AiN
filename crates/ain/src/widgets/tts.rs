//! Reads the selected text out loud. Not rebuilt natively yet: a placeholder that only names itself.

use gpui_kit::{Context, IntoElement, ParentElement, Render, Styled, Window, div, px};

use crate::{
    ui::Look,
    widget::{Meta, Widget, mount},
};

pub const META: Meta = Meta {
    tab: true,
    ..Meta::new(
        "tts",
        "Read aloud",
        "Reads the selected text out loud.",
        r#"<path d="M2.5 6.25v3.5h2.25L8 12.5v-9L4.75 6.25z"/><path d="M10.5 6a3 3 0 0 1 0 4"/>"#,
        |cx| mount(cx, |_| Placeholder),
    )
};

pub struct Placeholder;

impl Widget for Placeholder {}

impl Render for Placeholder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().text_size(px(12.0)).text_color(Look::of(cx).muted).child("Read aloud is being rebuilt.")
    }
}
