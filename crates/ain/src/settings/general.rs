//! Settings → General: how AiN starts, and how quickly the island answers the pointer.

use ain_core::{island::screens::ScreensChanged, settings};
use gpui_kit::{
    App, AppContext, Context, IntoElement, ParentElement, Render, Styled, Subscription, Window,
    component::{
        Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        switch::Switch,
    },
};

use super::controls::{Edit, Entry, Menu, Number, TextBox, group, page, row, wide_row};
use crate::{
    app::{self, Ain},
    config::DELAY_RANGE,
    screens,
    widget::follow,
};

const SCREEN_HINT: &str = "Where the pill sits. If that screen is unplugged, the pill moves to the primary one until it's back.";
const CERTIFICATE_HINT: &str = "Connects to servers whose certificate isn't trusted (self-signed, internal CA): AI providers, downloads and updates. Anyone on the network could then read and change the traffic. A company CA installed on the system is trusted without this.";
const SOURCE_HINT: &str = "Without internet, models come from here: a folder (USB drive, network share) or an http(s) address laid out like a models folder. Copy the models folder of a connected computer to make one.";
/// What turning certificate checks off says, once.
const CERTIFICATE_NOTE: &str = "Certificates are no longer checked: use this on a network you trust only";

pub struct General {
    /// Whether AiN launches at login; `None` until the system said, or when it can't say.
    autostart: Option<bool>,
    screen: Menu,
    open_delay: Number,
    close_delay: Number,
    models_source: TextBox,
    _settings: Subscription,
}

/// The screens to pick the pill's from, and the picker's value for the one saved.
fn screen_entries(cx: &App) -> (Vec<Entry>, String) {
    let chosen = cx.global::<Ain>().settings.general.screen.clone();
    let entries = screens::choices(&screens::connected(cx), chosen.as_deref())
        .into_iter()
        .map(|choice| Entry::new(choice.value, choice.label).detail(choice.detail).badge(choice.badge.unwrap_or_default()))
        .collect();
    (entries, chosen.unwrap_or_else(|| screens::PRIMARY.into()))
}

/// Saves where models come from without internet; "" is the internet.
fn set_models_source(cx: &mut App, source: &str) {
    let source = source.trim().to_string();
    if cx.global::<Ain>().settings.general.models_source != source {
        app::save(cx, |s| s.general.models_source = source);
    }
}

impl General {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let general = cx.global::<Ain>().settings.general.clone();
        let open_delay = Number::in_range(DELAY_RANGE, general.open_delay, cx, |ms, cx| app::save(cx, |s| s.general.open_delay = ms));
        let close_delay = Number::in_range(DELAY_RANGE, general.close_delay, cx, |ms, cx| app::save(cx, |s| s.general.close_delay = ms));
        // Asking the system can block: off the main thread.
        let asked = cx.background_spawn(async { settings::autostart() });
        cx.spawn(async move |general, cx| {
            let enabled = asked.await.map_err(|e| eprintln!("ain: {e}")).ok();
            let _ = general.update(cx, |general, cx| {
                general.autostart = enabled;
                cx.notify();
            });
        })
        .detach();
        let settings = cx.observe_global_in::<Ain>(window, |general, window, cx| {
            let now = cx.global::<Ain>().settings.general.clone();
            general.open_delay.sync(now.open_delay as f32, window, cx);
            general.close_delay.sync(now.close_delay as f32, window, cx);
            general.models_source.sync(&now.models_source, window, cx);
            general.show_screens(window, cx);
            cx.notify();
        });
        // A screen plugged in or out changes what there is to pick.
        let shown = window.window_handle();
        follow(cx, move |_, ScreensChanged(_), cx| {
            let general = cx.weak_entity();
            cx.defer(move |cx| {
                _ = shown.update(cx, |_, window, cx| general.update(cx, |general, cx| general.show_screens(window, cx)));
            });
        });
        let (entries, chosen) = screen_entries(cx);
        let screen = Menu::new(entries, &chosen, window, cx, |_, value, _, cx| {
            let screen = screens::setting(value);
            app::save(cx, |s| s.general.screen = screen);
        });
        let models_source = TextBox::line(&general.models_source, "The internet", false, window, cx, |_, edit, text, _, cx| {
            if edit == Edit::Done {
                set_models_source(cx, text);
            }
        });
        Self { autostart: None, screen, open_delay, close_delay, models_source, _settings: settings }
    }

    fn show_screens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (entries, chosen) = screen_entries(cx);
        self.screen.show(entries, &chosen, window, cx);
        cx.notify();
    }

    /// Opens the system's folder picker, and takes the folder chosen there as the models' source.
    fn choose_models_source(&self, cx: &mut Context<Self>) {
        let current = cx.global::<Ain>().settings.general.models_source.clone();
        let picked = cx.background_spawn(async move {
            let dialog = rfd::FileDialog::new();
            // An address is no folder to start from.
            if current.is_empty() || current.contains("://") { dialog } else { dialog.set_directory(current) }.pick_folder()
        });
        cx.spawn(async move |_, cx| {
            if let Some(folder) = picked.await {
                cx.update(|cx| set_models_source(cx, &folder.to_string_lossy()));
            }
        })
        .detach();
    }

    /// Turns launching at login on or off; the switch goes back if the system refuses.
    fn set_autostart(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let before = self.autostart;
        self.autostart = Some(enabled);
        cx.notify();
        let changed = cx.background_spawn(async move { settings::set_autostart(enabled) });
        cx.spawn(async move |general, cx| {
            if let Err(e) = changed.await {
                eprintln!("ain: couldn't change Launch at login: {e}");
                let _ = general.update(cx, |general, cx| {
                    general.autostart = before;
                    super::note(cx, format!("Couldn't change Launch at login: {e}"));
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

impl Render for General {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let autostart = Switch::new("autostart")
            .checked(self.autostart == Some(true))
            .disabled(self.autostart.is_none())
            .on_click(cx.listener(|general, enabled: &bool, _, cx| general.set_autostart(*enabled, cx)));
        let now = cx.global::<Ain>().settings.general.clone();
        let any_certificate = Switch::new("any-certificate").checked(now.accept_any_certificate).on_click(|on: &bool, _, cx| {
            let on = *on;
            app::save(cx, |s| s.general.accept_any_certificate = on);
            if on {
                super::note(cx, CERTIFICATE_NOTE);
            }
        });
        let source = h_flex()
            .items_center()
            .gap_2()
            .child(self.models_source.render_wide().flex_1())
            .child(
                Button::new("browse-models")
                    .label("Browse…")
                    .small()
                    .on_click(cx.listener(|general, _, _, cx| general.choose_models_source(cx))),
            )
            .children(
                (!now.models_source.is_empty())
                    .then(|| Button::new("default-models").label("Default").small().on_click(|_, _, cx| set_models_source(cx, ""))),
            );
        page("General", "How AiN starts, and how quickly the island answers the pointer.", cx)
            .child(group(
                Some("Startup"),
                vec![row("Launch at login", "Starts AiN when you sign in, so the island is there from the start.", autostart, cx)],
                cx,
            ))
            .child(group(
                Some("Island"),
                vec![
                    wide_row("Screen", SCREEN_HINT, self.screen.render(420.0, "Screen"), cx),
                    row(
                        "Open delay",
                        "How long the pointer rests on the pill before the island opens.",
                        self.open_delay.render("ms", cx),
                        cx,
                    ),
                    row("Close delay", "How long the island stays open once the pointer leaves it.", self.close_delay.render("ms", cx), cx),
                    row(
                        "Hide the pill",
                        "With the Hidden style, the pill only shows while the pointer rests at the top center of the screen.",
                        Button::new("to-appearance").label("Appearance").small().on_click(|_, _, cx| super::go(cx, "appearance")),
                        cx,
                    ),
                ],
                cx,
            ))
            .child(group(
                Some("Network"),
                vec![
                    row("Accept any certificate", CERTIFICATE_HINT, any_certificate, cx),
                    wide_row("Models source", SOURCE_HINT, source, cx),
                ],
                cx,
            ))
            .child(group(
                Some("App"),
                vec![row(
                    "Quit AiN",
                    "Closes the island and this window. Start AiN again from the Start menu.",
                    Button::new("quit").label("Quit").danger().small().on_click(|_, _, cx| app::quit(cx)),
                    cx,
                )],
                cx,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_network_rows_say_what_they_risk_and_what_they_need() {
        assert!(CERTIFICATE_HINT.contains("self-signed") && CERTIFICATE_HINT.contains("read and change the traffic"));
        assert!(SOURCE_HINT.contains("folder") && SOURCE_HINT.contains("http(s)"));
        assert!(CERTIFICATE_NOTE.contains("network you trust"));
    }
}
