//! Which apps use the microphone and the camera. Not rebuilt natively yet: a placeholder that only names itself.

use gpui_kit::{Context, IntoElement, ParentElement, Render, Styled, Window, div, px};

use crate::{
    ui::Look,
    widget::{Meta, Widget, mount},
};

pub const META: Meta = Meta {
    tab: true,
    ..Meta::new(
        "privacy",
        "Mic & camera",
        "Which apps use the microphone and the camera.",
        r#"<rect x="6" y="1.75" width="4" height="7.5" rx="2"/><path d="M3.5 7.5a4.5 4.5 0 0 0 9 0M8 12v2.25"/>"#,
        |cx| mount(cx, |_| Placeholder),
    )
};

pub struct Placeholder;

impl Widget for Placeholder {}

impl Render for Placeholder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().text_size(px(12.0)).text_color(Look::of(cx).muted).child("Mic & camera is being rebuilt.")
    }
}
