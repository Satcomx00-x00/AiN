//! What every view shares: the running features, the settings and the colors they give.

use std::sync::Arc;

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

/// Changes the settings and saves them; every view follows through the global.
pub fn save(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let mut next = cx.global::<Ain>().settings.clone();
    change(&mut next);
    let core = cx.global::<Ain>().services.core.clone();
    if let Err(e) = settings::set(&core, next.to_value()) {
        eprintln!("ain: couldn't save the settings: {e}");
    }
    cx.update_global::<Ain, _>(|ain, _| ain.apply(next));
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
