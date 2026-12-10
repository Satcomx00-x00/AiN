//! What every view shares: the running features, the settings and the colors they give.

use std::{sync::Arc, time::Duration};

use ain_core::{Services, settings};
use gpui_kit::{App, AssetSource, BorrowAppContext, Global, Result, SharedString};

use crate::{
    config::Settings,
    theme::{Palette, palette, theme_by_id},
    ui,
};

/// The app's shared state, as a GPUI global: views read it when they draw, and observe it to
/// follow the settings.
pub struct Ain {
    pub services: Arc<Services>,
    pub settings: Settings,
    pub palette: Palette,
}

impl Global for Ain {}

impl Ain {
    pub fn new(services: Arc<Services>) -> Self {
        let settings = Settings::parse(&settings::current(&services.core));
        Self { palette: colors(&settings), services, settings }
    }

    /// Takes new settings in: what was just saved here, or changed by another window.
    pub fn apply(&mut self, settings: Settings) {
        self.palette = colors(&settings);
        self.settings = settings;
    }
}

fn colors(settings: &Settings) -> Palette {
    let general = &settings.general;
    palette(theme_by_id(&general.theme), &general.pill_color, &general.accent_color)
}

/// Where a change to the settings stands, as the settings window says it at the foot of its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Saving {
    #[default]
    Saved,
    /// Changes are coming in: said until they stop for a moment.
    Pending,
    /// The last change couldn't be written.
    Failed,
}

impl Saving {
    pub fn label(self) -> &'static str {
        match self {
            Self::Saved => "Saved",
            Self::Pending => "Saving…",
            Self::Failed => "Not saved",
        }
    }
}

/// Where the last change stands, and which change that was.
#[derive(Default)]
pub struct SaveState {
    pub state: Saving,
    turn: usize,
}

impl Global for SaveState {}

/// How long after the last change "Saving…" becomes "Saved".
const SETTLED: Duration = Duration::from_millis(250);

/// Changes the settings and saves them; every view follows through the global.
pub fn save(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let mut next = cx.global::<Ain>().settings.clone();
    change(&mut next);
    let core = cx.global::<Ain>().services.core.clone();
    let written = settings::set(&core, next.to_value());
    cx.update_global::<Ain, _>(|ain, _| ain.apply(next));
    cx.default_global::<SaveState>();
    let state = if written.is_ok() { Saving::Pending } else { Saving::Failed };
    let turn = cx.update_global::<SaveState, _>(|saving, _| {
        (saving.state, saving.turn) = (state, saving.turn + 1);
        saving.turn
    });
    if let Err(e) = written {
        return crate::settings::problem(cx, "Your changes weren't saved", e, "SETTINGS_SAVE");
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SETTLED).await;
        cx.update(|cx| {
            cx.update_global::<SaveState, _>(|saving, _| {
                // A change made meanwhile has its own moment to wait.
                if saving.turn == turn {
                    saving.state = Saving::Saved;
                }
            });
        });
    })
    .detach();
}

/// Opens the settings window, at `target` when given: a section, or "widgets:<widget id>" for a
/// widget's card.
pub fn open_settings(cx: &mut App, target: Option<&str>) {
    crate::settings::open(cx, target);
}

/// How long quitting may take before the process is ended outright.
const QUIT_GRACE: std::time::Duration = std::time::Duration::from_secs(3);

/// Quits the app entirely: every window closes, the tray icon goes, shortcuts are released and the
/// process ends (background threads with it; helper processes are tied to it). If anything holds
/// the app up, the process still ends after `QUIT_GRACE`.
pub fn quit(cx: &mut App) {
    let _ = std::thread::Builder::new().name("quit-deadline".into()).spawn(|| {
        std::thread::sleep(QUIT_GRACE);
        ain_core::platform::end_now();
    });
    // The conversation's server holds the GPU: it goes with the app.
    cx.global::<Ain>().services.persona.shut_down();
    cx.quit();
}

/// Starts the app again and quits this one: after an update was installed, to run the new version.
pub fn restart(cx: &mut App) {
    // An AppImage is started through its own file, not the program unpacked from it.
    let program = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from).map_or_else(std::env::current_exe, Ok);
    match program {
        Ok(exe) => {
            if let Err(e) = std::process::Command::new(exe).spawn() {
                eprintln!("ain: couldn't start again: {e}");
            }
        }
        Err(e) => eprintln!("ain: couldn't find the app to start again: {e}"),
    }
    quit(cx);
}

/// The app's assets: its icons, which are drawn from markup kept beside what they stand for (see
/// `ui::icon`), then whatever the component library ships.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        match path.strip_prefix(ui::INLINE) {
            Some(markup) => Ok(Some(ui::icon_document(markup).into_bytes().into())),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}
