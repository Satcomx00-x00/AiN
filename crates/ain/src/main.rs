//! AiN: a dynamic-island style widget bar for the desktop, drawn natively with GPUI.

// No console window on Windows, in the app as installed.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod config;
mod draw;
mod focus;
mod geometry;
mod greeting;
mod island;
mod locale;
mod motion;
mod notices;
mod options;
mod panel;
mod screens;
mod settings;
mod shortcuts;
mod surfaces;
mod theme;
mod tray;
mod try_it;
mod ui;
mod wallpaper;
mod widget;
mod widgets;

use std::sync::Arc;

use ain_core::Paths;

fn main() {
    // `ain --cleanup`: undo what the app registered outside its files, and stop there. Before the
    // crash log, which would recreate the data folder a purge removes.
    if let Some(request) = ain_core::cleanup::Request::parse(std::env::args()) {
        std::process::exit(ain_core::cleanup::run(&request));
    }
    ain_core::log_panics();
    // AIN_HOME keeps everything under one folder instead of the system's: tests, and trying a
    // build without touching the installed app's settings.
    let portable = std::env::var_os("AIN_HOME").map(|home| Paths::under(std::path::Path::new(&home)));
    let Some(paths) = portable.or_else(Paths::system) else {
        eprintln!("ain: this system has no folder for the app's settings");
        std::process::exit(1);
    };
    let services = match ain_core::start(paths) {
        Ok(services) => Arc::new(services),
        Err(e) => {
            eprintln!("ain: couldn't start: {e}");
            std::process::exit(1);
        }
    };
    let application = gpui_kit::application().with_assets(app::Assets);
    #[cfg(target_os = "linux")]
    let application = match island::windowing() {
        Some(request) => application.with_windowing(request),
        None => application,
    };
    application.run(move |cx| {
        // The component library the settings window is drawn with: before anything else.
        gpui_kit::init(cx);
        // Animations that aren't needed to understand anything stay still when the system says so.
        cx.set_reduce_motion(motion::prefers_reduced_motion());
        cx.set_global(app::Ain::new(services));
        screens::init(cx);
        wallpaper::init(cx);
        island::Island::open(cx);
        surfaces::toasts::init(cx);
        tray::init(cx);
        shortcuts::init(cx);
        surfaces::zones::init(cx);
        settings::try_at_start(cx);
        try_it::at_start(cx);
    });
}
