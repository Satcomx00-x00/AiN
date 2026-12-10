//! What AiN does without a window: the features' OS backends, the settings, the AI providers,
//! screen captures and updates. The app crate draws the island over it.

pub mod capture;
pub mod cleanup;
pub mod common;
pub mod config;
mod core;
mod error;
pub mod features;
pub mod island;
pub mod net;
pub mod notifications;
pub mod platform;
pub mod popup;
pub mod providers;
pub mod renamed;
pub mod secrets;
pub mod settings;
pub mod toasts;
pub mod updater;

pub use core::{Core, Event, Paths};
pub use error::{Error, Res};

/// Where a panic is written down: the app has no console once installed, so what made it stop
/// would be lost. In its data folder, beside its settings.
fn crash_log() -> Option<std::path::PathBuf> {
    Some(dirs::data_dir()?.join(renamed::NEW_ID).join("crash.log"))
}

/// Writes every panic to the crash log (when, which thread, where, why, and the backtrace), then
/// lets Rust report it as usual.
pub fn log_panics() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(path) = crash_log() {
            let thread = std::thread::current();
            let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let backtrace = std::backtrace::Backtrace::force_capture();
            let entry = format!("--- panic at unix time {when}, thread {:?}\n{info}\n{backtrace}\n", thread.name().unwrap_or("unnamed"));
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .and_then(|mut f| std::io::Write::write_all(&mut f, entry.as_bytes()));
        }
        report(info);
    }));
}

/// Everything that runs behind the island, started once.
pub struct Services {
    pub core: Core,
    pub stats: features::stats::StatsFeed,
    pub clipboard: std::sync::Arc<features::clipboard::Clipboard>,
    pub media: features::media::Media,
    pub volume: features::volume::Volume,
    pub privacy: features::privacy::Privacy,
    pub palette: std::sync::Arc<features::palette::Palette>,
    pub zones: std::sync::Arc<features::zones::Zones>,
    pub updates: std::sync::Arc<updater::Updates>,
    pub notifications: std::sync::Arc<notifications::Notifications>,
    #[cfg(feature = "speech")]
    pub dictation: std::sync::Arc<features::dictation::Dictation>,
    #[cfg(feature = "speech")]
    pub tts: std::sync::Arc<features::tts::Tts>,
    #[cfg(feature = "speech")]
    pub transcript: std::sync::Arc<features::transcript::Transcript>,
    #[cfg(feature = "speech")]
    pub spelling: std::sync::Arc<features::spelling::Spelling>,
    #[cfg(feature = "speech")]
    pub persona: std::sync::Arc<features::persona::Persona>,
    #[cfg(feature = "speech")]
    pub cockpit: std::sync::Arc<features::cockpit::Cockpit>,
}

/// Carries over what the app had under its old name, then starts the settings and every feature.
pub fn start(paths: Paths) -> Res<Services> {
    // Only the installed app carries its old name's data and login entry over, not a portable run.
    let installed = Paths::system().is_some_and(|system| system.config == paths.config);
    if installed {
        renamed::move_data();
    }
    let core = Core::new(paths);
    settings::init(&core);
    if installed {
        renamed::move_autostart();
    }
    Ok(Services {
        stats: features::stats::init()?,
        clipboard: features::clipboard::init(&core)?,
        media: features::media::init(&core)?,
        volume: features::volume::init(&core)?,
        privacy: features::privacy::init(&core)?,
        palette: features::palette::init(&core)?,
        zones: features::zones::init(&core)?,
        updates: updater::init(&core)?,
        notifications: notifications::init(&core),
        #[cfg(feature = "speech")]
        dictation: features::dictation::init(&core)?,
        #[cfg(feature = "speech")]
        tts: features::tts::init(&core)?,
        #[cfg(feature = "speech")]
        transcript: features::transcript::init(&core)?,
        #[cfg(feature = "speech")]
        spelling: features::spelling::init(&core)?,
        #[cfg(feature = "speech")]
        persona: features::persona::init(&core)?,
        #[cfg(feature = "speech")]
        cockpit: features::cockpit::init(&core)?,
        core,
    })
}
