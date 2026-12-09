//! A tray icon: the way to reach settings and to quit, since the island has no window chrome.

use gpui_kit::App;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

use crate::app;

const SETTINGS: &str = "settings";
const UPDATES: &str = "updates";
const QUIT: &str = "quit";

/// What the tray asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Settings,
    Updates,
    Quit,
}

fn icon() -> Option<Icon> {
    let image = image::load_from_memory(include_bytes!("../icons/32x32.png")).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height).ok()
}

fn build() -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::new();
    menu.append_items(&[
        &MenuItem::with_id(SETTINGS, "Settings…", true, None),
        &MenuItem::with_id(UPDATES, "Check for Updates…", true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(QUIT, "Quit AiN", true, None),
    ])?;
    let mut tray = TrayIconBuilder::new().with_id("island").with_tooltip("AiN").with_menu(Box::new(menu)).with_menu_on_left_click(false);
    if let Some(icon) = icon() {
        tray = tray.with_icon(icon);
    }
    Ok(tray.build()?)
}

/// Shows the tray icon and acts on its menu, for the life of the app. Without a tray (a desktop
/// that has none), the island's own buttons still reach settings and quit.
pub fn init(cx: &mut App) {
    let tray = match build() {
        Ok(tray) => tray,
        Err(e) => return eprintln!("ain: no tray icon: {e}"),
    };
    // The tray's events arrive on its own callbacks: hand them over to the app's thread.
    let (asked, asks) = async_channel::unbounded();
    let from_menu = asked.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        let ask = match event.id().as_ref() {
            SETTINGS => Ask::Settings,
            UPDATES => Ask::Updates,
            QUIT => Ask::Quit,
            _ => return,
        };
        let _ = from_menu.try_send(ask);
    })));
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            let _ = asked.try_send(Ask::Settings);
        }
    }));
    cx.spawn(async move |cx| {
        // Kept here so the icon stays for as long as the app runs.
        let _tray = tray;
        while let Ok(ask) = asks.recv().await {
            cx.update(|cx| match ask {
                Ask::Settings => app::open_settings(cx, None),
                // Settings' About section shows the result as it comes.
                Ask::Updates => {
                    app::open_settings(cx, Some("about"));
                    crate::settings::check_for_updates(cx);
                }
                Ask::Quit => app::quit(cx),
            });
        }
    })
    .detach();
}
