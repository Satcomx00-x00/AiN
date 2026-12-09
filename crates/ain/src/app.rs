//! What every view shares: the running features, the settings and the colors they give.

use std::sync::Arc;

use ain_core::{Services, settings};
use gpui_kit::{App, AssetSource, BorrowAppContext, Global, Result, SharedString};

use crate::{
    config::Settings,
    theme::{Palette, palette, theme_by_id},
    widget,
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

/// The app's icons, drawn from 16×16 stroke outlines kept beside what they stand for.
pub struct Assets;

/// Lucide's "settings" cog (ISC), scaled from its 24 grid.
const GEAR: &str = r#"<g transform="scale(0.6667)" stroke-width="2.25"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></g>"#;
const POWER: &str = r#"<path d="M8 2v6"/><path d="M4.6 4.2a5.25 5.25 0 1 0 6.8 0"/>"#;

/// Icons that belong to no widget, by name.
const OWN: &[(&str, &str)] = &[("gear", GEAR), ("power", POWER)];

/// The path an icon is served at: `icon("gear")`, or a widget's id.
pub fn icon(name: &str) -> SharedString {
    format!("icons/{name}.svg").into()
}

fn outline(name: &str) -> Option<&'static str> {
    OWN.iter()
        .find(|(own, _)| *own == name)
        .map(|(_, inner)| *inner)
        .or_else(|| widget::CATALOGUE.iter().find(|meta| meta.id == name).map(|meta| meta.icon))
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        let Some(inner) = path.strip_prefix("icons/").and_then(|file| file.strip_suffix(".svg")).and_then(outline) else {
            return gpui_kit::assets::Assets.load(path);
        };
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">{inner}</svg>"#
        );
        Ok(Some(svg.into_bytes().into()))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}
