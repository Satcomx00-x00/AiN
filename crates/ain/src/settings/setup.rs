//! "Needs setup": the mark on a widget whose required options are left empty, in the menu, in the
//! list of widgets and on its own page.

use ain_core::secrets;
use gpui_kit::{
    App, AppContext, BorrowAppContext, Div, Global, InteractiveElement, ParentElement, SharedString, Stateful, StatefulInteractiveElement,
    Styled, component::tooltip::Tooltip, div, px,
};

use crate::{
    app::Ain,
    options::{Field, Kind, unset, unset_hint},
    ui,
    widget::{CATALOGUE, Meta},
};

/// The mark's colors: its text, and the dot in the menu (the fill is the dot's, faded).
const TEXT: u32 = 0xffb340;
const WARN: u32 = 0xff9f0a;

/// Which required secrets the credential store holds, by widget and key, as far as it said.
#[derive(Default)]
pub struct Secrets(Vec<(&'static str, &'static str, bool)>);

impl Global for Secrets {}

/// The keys of the secrets a widget can't do without.
pub fn required_secrets(fields: &'static [Field]) -> Vec<&'static str> {
    fields.iter().filter(|field| field.required && matches!(field.kind, Kind::Secret { .. })).map(|field| field.key).collect()
}

/// The labels of a widget's required options left empty.
pub fn missing(meta: &Meta, cx: &App) -> Vec<&'static str> {
    let settings = &cx.global::<Ain>().settings;
    let known = cx.try_global::<Secrets>();
    // Unreadable or not asked yet, the credential store can't say a secret is missing: no mark rather than a false one.
    let saved =
        |key: &str| known.and_then(|known| known.0.iter().find(|(id, k, _)| *id == meta.id && *k == key)).is_none_or(|known| known.2);
    unset(meta.options, |key| settings.option(meta.id, key), saved)
}

/// Takes what the credential store said of one of a widget's secrets; the marks follow.
pub fn set_saved(cx: &mut App, id: &'static str, key: &'static str, saved: bool) {
    if !required_secrets(CATALOGUE.iter().find(|meta| meta.id == id).map_or(&[], |meta| meta.options)).contains(&key) {
        return;
    }
    cx.default_global::<Secrets>();
    cx.update_global::<Secrets, _>(|secrets, _| {
        secrets.0.retain(|(other, k, _)| (*other, *k) != (id, key));
        secrets.0.push((id, key, saved));
    });
}

/// Asks the credential store which required secrets are saved. It can wait on the system: off the main thread.
pub fn ask(cx: &mut App) {
    cx.default_global::<Secrets>();
    for meta in CATALOGUE {
        let keys = required_secrets(meta.options);
        if keys.is_empty() {
            continue;
        }
        let id = meta.id;
        let asked = cx.background_spawn({
            let keys: Vec<String> = keys.iter().map(|key| key.to_string()).collect();
            async move { secrets::saved_keys(id, &keys) }
        });
        cx.spawn(async move |cx| {
            let Ok(saved) = asked.await.map_err(|e| eprintln!("ain: couldn't read the credential store: {e}")) else { return };
            cx.update(|cx| {
                for (key, saved) in keys.into_iter().zip(saved) {
                    set_saved(cx, id, key, saved);
                }
            });
        })
        .detach();
    }
}

/// "Needs setup", while a required option is left empty; pointed at, it says which.
pub fn badge(meta: &Meta, cx: &App) -> Option<Stateful<Div>> {
    let missing = missing(meta, cx);
    (!missing.is_empty()).then(|| {
        let hint = unset_hint(&missing);
        div()
            .id(SharedString::from(format!("needs-setup-{}", meta.id)))
            .flex_none()
            .px_2()
            .py_0p5()
            .rounded_full()
            .bg(ui::faded(WARN, 0.14))
            .text_xs()
            .text_color(ui::color(TEXT))
            .child("Needs setup")
            .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
    })
}

/// The menu's dot beside a widget that needs setting up.
pub fn dot(meta: &Meta, cx: &App) -> Option<Div> {
    (!missing(meta, cx).is_empty()).then(|| div().size(px(7.0)).flex_none().rounded_full().bg(ui::color(WARN)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_required_secrets_are_asked_of_the_credential_store() {
        const FIELDS: &[Field] = &[
            Field::new("token", "Token", Kind::Secret { placeholder: "" }).required(),
            Field::new("spare", "Spare token", Kind::Secret { placeholder: "" }),
            Field::new("city", "City", Kind::Text { default: "", placeholder: "", multiline: false }).required(),
        ];
        assert_eq!(required_secrets(FIELDS), ["token"]);
        assert!(required_secrets(&[]).is_empty());
    }
}
