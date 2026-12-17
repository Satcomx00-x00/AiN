//! What a widget is: something the island shows on its pill (a glance), in a tab (its view), or both.

use ain_core::{Event, popup::Surface};
use gpui_kit::{AnyView, App, AppContext, Context, Entity, Render, SharedString, Subscription};

use crate::{
    app::Ain,
    options::Field,
    panel::{PanelBody, PanelCx},
    widgets,
};

/// How a glance asks to be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Something asks for attention (a timer that ended…).
    Alert,
    Muted,
}

/// A small indicator drawn before a glance's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Mic,
    Camera,
    /// Music bars.
    Eq,
    Rec,
}

/// A small picture drawn first in a glance, e.g. album art. Two are equal when they are the same picture.
#[derive(Clone)]
pub struct Art(pub std::sync::Arc<gpui_kit::RenderImage>);

impl PartialEq for Art {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for Art {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Art")
    }
}

/// A widget's short status for a glance spot on the collapsed pill.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Glance {
    pub text: SharedString,
    /// 0–1, drawn as a mini ring.
    pub progress: Option<f32>,
    /// Recent values in 0–100, drawn as a mini sparkline.
    pub spark: Option<Vec<f32>>,
    /// 0–1, drawn as a slim level bar.
    pub level: Option<f32>,
    /// A small image drawn first, e.g. album art.
    pub art: Option<Art>,
    /// A widget's icon (its inner SVG markup) drawn before the rest: Settings → Pill adds it.
    pub icon: Option<&'static str>,
    pub mark: Option<Mark>,
    pub tone: Option<Tone>,
    /// Widens the collapsed pill while shown, like a live activity.
    pub wide: bool,
}

impl Glance {
    pub fn text(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }
}

/// One beat of the island's clock: once per second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tick {
    /// Unix time in milliseconds.
    pub now: u64,
    /// True while this widget's tab is on screen.
    pub visible: bool,
}

/// A widget, once set up. It renders its tab; every other part is optional. A widget whose data
/// arrives between beats calls `cx.notify()`: the island redraws its glance at once.
pub trait Widget: Render + Sized + 'static {
    /// Status for a glance spot, or `None` when there is nothing to say.
    fn glance(&self, _now: u64, _cx: &App) -> Option<Glance> {
        None
    }

    /// Runs once per second while the widget is placed.
    fn tick(&mut self, _tick: Tick, _cx: &mut Context<Self>) {}

    /// A color (0xRRGGBB) that tints the island while this widget is in focus.
    fn ambient(&self) -> Option<u32> {
        None
    }

    /// The body of its overview panel (`Meta::overview`), drawn here, from the widget's own state.
    /// `None` when there is nothing to put in it. The overview supplies the frame.
    fn panel(&mut self, _panel: &mut PanelCx, _cx: &mut Context<Self>) -> Option<PanelBody> {
        None
    }
}

/// A set-up widget, whatever its type: how the island holds them.
pub trait Mounted {
    fn glance(&self, now: u64, cx: &App) -> Option<Glance>;
    fn tick(&self, tick: Tick, cx: &mut App);
    fn ambient(&self, cx: &App) -> Option<u32>;
    fn view(&self) -> AnyView;
    /// Its overview panel's body, see `Widget::panel`.
    fn panel(&self, panel: &mut PanelCx, cx: &mut App) -> Option<PanelBody>;
    /// Another hold on the same widget: the island and the overview share one.
    fn share(&self) -> Box<dyn Mounted>;
    /// Calls `changed` whenever the widget has something new to show, until the subscription is dropped.
    fn on_change(&self, cx: &mut App, changed: Box<dyn Fn(&mut App)>) -> Subscription;
}

impl<W: Widget> Mounted for Entity<W> {
    fn glance(&self, now: u64, cx: &App) -> Option<Glance> {
        self.read(cx).glance(now, cx)
    }

    fn tick(&self, tick: Tick, cx: &mut App) {
        self.update(cx, |widget, cx| widget.tick(tick, cx));
    }

    fn ambient(&self, cx: &App) -> Option<u32> {
        self.read(cx).ambient()
    }

    fn view(&self) -> AnyView {
        self.clone().into()
    }

    fn panel(&self, panel: &mut PanelCx, cx: &mut App) -> Option<PanelBody> {
        self.update(cx, |widget, cx| widget.panel(panel, cx))
    }

    fn share(&self) -> Box<dyn Mounted> {
        Box::new(self.clone())
    }

    fn on_change(&self, cx: &mut App, changed: Box<dyn Fn(&mut App)>) -> Subscription {
        cx.observe(self, move |_, cx| changed(cx))
    }
}

/// Sets a widget up.
pub type Mount = fn(&mut App) -> Box<dyn Mounted>;

/// Builds a widget's own part of its Settings page, in the Settings window.
pub type SettingsPanel = fn(&mut gpui_kit::Window, &mut App) -> AnyView;

/// Something a widget can do on a global shortcut. Its full id is `<widget id>.<command id>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// Default shortcut, e.g. "Super+Shift+KeyB" (keys named as in `KeyboardEvent.code`); `None` for none.
    pub shortcut: Option<&'static str>,
    /// Where it shows: the small launcher popup, a full-screen capture of the monitor under the
    /// pointer, or nowhere: the feature acts on the key press (and release, for "hold to talk").
    pub surface: Surface,
}

/// What the island and the settings know of a widget before it is set up.
pub struct Meta {
    /// 2–32 lowercase letters, digits or dashes; also its icon's name and its options' key.
    pub id: &'static str,
    pub label: &'static str,
    /// One line for the settings window.
    pub description: &'static str,
    /// Inner SVG markup of a 16×16 stroke icon.
    pub icon: &'static str,
    /// Whether it can speak on the collapsed pill.
    pub glance: bool,
    /// Whether it has a tab.
    pub tab: bool,
    /// The overview panel it gives (`surfaces::overview::model::Panel::id`), when it has one. A
    /// widget lives on the pill (`glance`, `tab`), in the overview, or on both; the user's choice of
    /// panels to hide is kept under this id, so it never changes once shipped.
    pub overview: Option<&'static str>,
    /// How tall the open panel is while its tab is shown; the usual 156 px when `None`.
    pub panel_height: Option<f32>,
    /// What the user can set, drawn in Settings under the widget.
    pub options: &'static [Field],
    /// Actions on global shortcuts.
    pub commands: &'static [Command],
    /// Extra controls for this widget's page in Settings, under its options: for setup an option
    /// can't express, like downloading a model, and for the options marked `in_panel`.
    pub settings_panel: Option<SettingsPanel>,
    pub mount: Mount,
}

impl Meta {
    /// A widget with no tab, no glance, no options and no commands yet: fill in what it has.
    pub const fn new(id: &'static str, label: &'static str, description: &'static str, icon: &'static str, mount: Mount) -> Self {
        Self {
            id,
            label,
            description,
            icon,
            glance: false,
            tab: false,
            overview: None,
            panel_height: None,
            options: &[],
            commands: &[],
            settings_panel: None,
            mount,
        }
    }
}

/// The widgets that are set up, one of each: the island's pill and the overview's panels show the
/// same widget, with the state it keeps.
#[derive(Default)]
struct Instances(Vec<(&'static str, Box<dyn Mounted>)>);

impl gpui_kit::Global for Instances {}

/// The set-up widget `meta` describes: the one already running, or a new one.
pub fn instance(cx: &mut App, meta: &'static Meta) -> Box<dyn Mounted> {
    if let Some((_, widget)) = cx.default_global::<Instances>().0.iter().find(|(id, _)| *id == meta.id) {
        return widget.share();
    }
    let widget = (meta.mount)(cx);
    let held = widget.share();
    cx.global_mut::<Instances>().0.push((meta.id, held));
    widget
}

/// Sets up the widget `new` builds.
pub fn mount<W: Widget>(cx: &mut App, new: impl FnOnce(&mut Context<W>) -> W) -> Box<dyn Mounted> {
    Box::new(cx.new(new))
}

/// Calls `on_event` on this view with every `E` the features broadcast from now on, for as long
/// as the view lives. Call it when the view is built; `on_event` usually ends with `cx.notify()`.
pub fn follow<E: Event, V: 'static>(cx: &mut Context<V>, on_event: impl Fn(&mut V, E, &mut Context<V>) + 'static) {
    let events = cx.global::<Ain>().services.core.watch::<E>();
    cx.spawn(async move |view, cx| {
        while let Ok(event) = events.recv().await {
            if view.update(cx, |view, cx| on_event(view, event, cx)).is_err() {
                return;
            }
        }
    })
    .detach();
}

/// Every widget the app knows about. Where each shows up is chosen in Settings.
pub const CATALOGUE: &[Meta] = &[
    widgets::clock::META,
    widgets::timer::META,
    widgets::clipboard::META,
    widgets::stats::META,
    widgets::media::META,
    widgets::volume::META,
    widgets::privacy::META,
    widgets::screenshot::META,
    widgets::zones::META,
    widgets::dictation::META,
    widgets::transcript::META,
    widgets::tts::META,
    widgets::spelling::META,
    widgets::persona::META,
    widgets::cockpit::META,
    widgets::palette::META,
    widgets::overview::META,
    widgets::wings::META,
    widgets::notifications::META,
];

/// The widget that gives the overview panel `panel`, if one does.
pub fn of_panel(panel: &str) -> Option<&'static Meta> {
    CATALOGUE.iter().find(|meta| meta.overview == Some(panel))
}

pub fn by_id(id: &str) -> Option<&'static Meta> {
    CATALOGUE.iter().find(|meta| meta.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::is_id;

    #[test]
    fn every_widget_has_a_valid_unique_id_and_somewhere_to_show() {
        for (i, meta) in CATALOGUE.iter().enumerate() {
            assert!(is_id(meta.id), "{}", meta.id);
            assert!(CATALOGUE[..i].iter().all(|other| other.id != meta.id), "{} twice", meta.id);
            assert!(
                meta.glance || meta.tab || meta.overview.is_some() || !meta.commands.is_empty() || !meta.options.is_empty(),
                "{} shows nowhere and does nothing",
                meta.id
            );
        }
    }

    /// The overview's panels are drawn by the overview, but each one answers to the widget that
    /// declares it: none twice, none unknown, and every panel that isn't the app's own has one.
    #[test]
    fn every_overview_panel_has_exactly_one_widget_unless_it_is_the_apps_own() {
        use crate::surfaces::overview::model::Panel;
        const APP_OWN: [Panel; 2] = [Panel::Update, Panel::Quick];
        let ids: Vec<&str> = Panel::ALL.iter().map(|panel| panel.id()).collect();
        for meta in CATALOGUE {
            if let Some(panel) = meta.overview {
                assert!(ids.contains(&panel), "{} gives a panel, {panel}, that the overview doesn't draw", meta.id);
                assert_eq!(CATALOGUE.iter().filter(|other| other.overview == Some(panel)).count(), 1, "{panel} given twice");
            }
        }
        for panel in Panel::ALL {
            assert_eq!(of_panel(panel.id()).is_none(), APP_OWN.contains(&panel), "{}", panel.id());
        }
    }
}
