//! Settings → General: how AiN starts, and how quickly the island answers the pointer.

use ain_core::settings;
use gpui_kit::{
    AppContext, Context, IntoElement, ParentElement, Render, Subscription, Window,
    component::{
        Disableable, Sizable,
        button::{Button, ButtonVariants},
        switch::Switch,
    },
};

use super::controls::{Number, group, page, row};
use crate::{
    app::{self, Ain},
    config::DELAY_RANGE,
};

pub struct General {
    /// Whether AiN launches at login; `None` until the system said, or when it can't say.
    autostart: Option<bool>,
    open_delay: Number,
    close_delay: Number,
    _settings: Subscription,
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
            cx.notify();
        });
        Self { autostart: None, open_delay, close_delay, _settings: settings }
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
        page("General", "How AiN starts, and how quickly the island answers the pointer.", cx)
            .child(group(
                Some("Startup"),
                vec![row("Launch at login", "Starts AiN when you sign in, so the island is there from the start.", autostart, cx)],
                cx,
            ))
            .child(group(
                Some("Island"),
                vec![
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
