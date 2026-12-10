//! Zones, as PowerToys' FancyZones: drag a window with Shift held to snap it into a zone (Ctrl too
//! to span several), pick a zone from the keyboard, or send a window to the next or previous zone,
//! on to the other screens. A tool only: no tab, no glance.

use ain_core::{
    features::zones::{self as backend, Frac, Support, Template},
    popup::Surface,
};
use gpui_kit::{
    AppContext, Context, Empty, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Window,
    component::{ActiveTheme, Disableable, Sizable, button::Button, h_flex, v_flex},
    div,
    prelude::FluentBuilder,
    px,
};
use serde_json::Value;

use super::speech_settings::{note, panel, section};
use crate::{
    app::Ain,
    options::{Field, Kind},
    ui::{color, faded},
    widget::{Command, Meta, Widget, mount},
};

const ICON: &str = r#"<rect x="1.75" y="2.75" width="12.5" height="10.5" rx="1.75"/><path d="M7 2.75v10.5M7 8h7.25"/>"#;

pub const TEMPLATES: &[(&str, &str)] =
    &[("priorityGrid", "Priority grid"), ("columns", "Columns"), ("rows", "Rows"), ("grid", "Grid"), ("focus", "Focus")];

const TEMPLATE: Field = Field::new("template", "Layout", Kind::Choice { default: "priorityGrid", choices: TEMPLATES });
const COUNT: Field = Field::new("count", "Zones", Kind::Number { default: 3.0, min: 1.0, max: 9.0, step: 1.0, unit: "", boxed: false });
const SPACING: Field =
    Field::new("spacing", "Space around zones", Kind::Number { default: 16.0, min: 0.0, max: 64.0, step: 2.0, unit: "px", boxed: false });

pub const META: Meta = Meta {
    options: &[
        TEMPLATE,
        COUNT,
        SPACING,
        Field::new(
            "drag",
            "Show zones while dragging a window",
            Kind::Choice { default: "shift", choices: &[("shift", "While Shift is held"), ("always", "Always"), ("off", "Never")] },
        )
        .hint("Release the window over a zone to snap it there; hold Ctrl as well to span several. With Always, Shift hides them."),
        Field::new("rotate", "Stack the zones on portrait screens", Kind::Toggle(true)),
        Field::new("across", "Next and previous zone go on to the other screens", Kind::Toggle(true)),
    ],
    commands: &[
        Command {
            id: "pick",
            label: "Snap to a zone",
            description: "Shows the zones: press a zone's number or click it; ← and → for another screen.",
            shortcut: Some("Ctrl+Alt+Super+KeyZ"),
            surface: Surface::Action,
        },
        Command {
            id: "next",
            label: "Move to the next zone",
            description: "The window you're in, to the next zone; after the last, the next screen's first.",
            shortcut: Some("Ctrl+Alt+Super+ArrowRight"),
            surface: Surface::Action,
        },
        Command {
            id: "previous",
            label: "Move to the previous zone",
            description: "The window you're in, to the previous zone.",
            shortcut: Some("Ctrl+Alt+Super+ArrowLeft"),
            surface: Surface::Action,
        },
    ],
    // A preview of the layout chosen above, and what the system allows.
    settings_panel: Some(|_, cx| cx.new(Panel::new).into()),
    ..Meta::new("zones", "Zones", "Snap windows into a layout of zones, on every screen.", ICON, |cx| mount(cx, |_| Zones))
};

/// Never placed: the layout has nowhere to put a widget without a tab or a glance.
pub struct Zones;

impl Widget for Zones {}

impl Render for Zones {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The preview's size: a screen in miniature.
const PREVIEW: (f32, f32) = (320.0, 180.0);
/// How much smaller the preview is than a screen: its gaps shrink as much.
const PREVIEW_SCALE: f32 = 0.16;

const INSTALL: &str = "Install the GNOME Shell helper";

/// Half the preview's gap for `spacing` pixels on a screen: half goes around the screen and half
/// around each zone, so every gap is the whole spacing.
pub fn half_gap(spacing: f32) -> f32 {
    spacing * PREVIEW_SCALE / 2.0
}

/// Where a zone (a fraction of a screen) is drawn in a preview `size` big: left, top, width, height.
pub fn preview_zone(zone: &Frac, size: (f32, f32), spacing: f32) -> (f32, f32, f32, f32) {
    let half = half_gap(spacing);
    let (width, height) = (size.0 - 2.0 * half, size.1 - 2.0 * half);
    let (x, y, w, h) = (zone.x as f32, zone.y as f32, zone.w as f32, zone.h as f32);
    (2.0 * half + x * width, 2.0 * half + y * height, (w * width - 2.0 * half).max(0.0), (h * height - 2.0 * half).max(0.0))
}

/// The layout a saved option names, or the default one.
fn template(saved: Option<&Value>) -> Template {
    serde_json::from_value(TEMPLATE.value(saved)).unwrap_or(Template::PriorityGrid)
}

/// What the panel says of the system under the preview, and whether it offers the GNOME helper.
#[derive(Debug, Default, PartialEq, Eq)]
struct Helper {
    /// "" for nothing to say.
    note: String,
    offered: bool,
    installing: bool,
}

impl Helper {
    fn of(support: &Support) -> Self {
        Self { note: support.note.clone().unwrap_or_default(), offered: support.install, installing: false }
    }

    fn start(&mut self) {
        self.installing = true;
    }

    fn installed(&mut self, result: Result<(), String>) {
        self.installing = false;
        match result {
            Ok(()) => {
                self.offered = false;
                self.note = "Installed. Log out and back in once: GNOME starts it at login.".into();
            }
            Err(e) => self.note = format!("Couldn't install it: {e}"),
        }
    }

    /// The install button's text and whether it can be pressed, while it is offered.
    fn button(&self) -> Option<(&'static str, bool)> {
        self.offered.then_some(if self.installing { ("Installing…", false) } else { (INSTALL, true) })
    }
}

struct Panel {
    helper: Helper,
    _settings: Subscription,
}

impl Panel {
    fn new(cx: &mut Context<Self>) -> Self {
        // Asking GNOME's helper waits on the session bus: off the main thread.
        let asked = cx.background_spawn(async { backend::support() });
        cx.spawn(async move |panel, cx| {
            let support = asked.await;
            let _ = panel.update(cx, |panel, cx| {
                panel.helper = Helper::of(&support);
                cx.notify();
            });
        })
        .detach();
        // The options above are drawn by the page, which saves a change without redrawing this panel.
        Self { helper: Helper::default(), _settings: cx.observe_global::<Ain>(|_, cx| cx.notify()) }
    }

    /// GNOME on Wayland needs AiN's helper extension to move windows: installed from here.
    fn install(&mut self, cx: &mut Context<Self>) {
        self.helper.start();
        cx.notify();
        let installed = cx.background_spawn(async { backend::install_helper().map_err(|e| e.to_string()) });
        cx.spawn(async move |panel, cx| {
            let result = installed.await;
            let _ = panel.update(cx, |panel, cx| {
                panel.helper.installed(result);
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ain = cx.global::<Ain>();
        let settings = &ain.settings;
        let count = COUNT.value(settings.option(META.id, COUNT.key)).as_f64().unwrap_or(3.0) as u32;
        let spacing = SPACING.value(settings.option(META.id, SPACING.key)).as_f64().unwrap_or(16.0) as f32;
        let zones = backend::layout(template(settings.option(META.id, TEMPLATE.key)), count, false);
        let (accent, theme) = (ain.palette.accent, cx.theme());
        let cells = zones.iter().enumerate().map(|(at, zone)| {
            let (left, top, width, height) = preview_zone(zone, PREVIEW, spacing);
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .h(px(height))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .border_1()
                .border_color(faded(accent, 0.8))
                .bg(faded(accent, 0.22))
                .text_color(theme.foreground)
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(SharedString::from((at + 1).to_string()))
        });
        let preview = div()
            .relative()
            .flex_none()
            .w(px(PREVIEW.0))
            .h(px(PREVIEW.1))
            .rounded(px(10.0))
            .border_1()
            .border_color(theme.border)
            .bg(color(0x000000).opacity(0.12))
            .children(cells);
        let button = self.helper.button().map(|(label, enabled)| {
            Button::new("install-zones-helper")
                .label(label)
                .small()
                .disabled(!enabled)
                .on_click(cx.listener(|panel, _, _, cx| panel.install(cx)))
        });
        let said = v_flex()
            .gap_2()
            .px_4()
            .py_3()
            .child(preview)
            .when(!self.helper.note.is_empty(), |said| said.child(note(self.helper.note.clone(), cx)))
            .when_some(button, |said, button| said.child(h_flex().child(button)));
        panel().child(section("Preview", vec![said.into_any_element()], cx))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn default_of(key: &str) -> Value {
        META.options.iter().find(|field| field.key == key).map(|field| field.value(None)).unwrap_or(Value::Null)
    }

    #[test]
    fn is_a_tool_on_shortcuts_the_backend_acts_on_with_no_tab_or_glance() {
        assert!(!META.tab && !META.glance && META.settings_panel.is_some());
        let commands: Vec<(&str, Surface)> = META.commands.iter().map(|command| (command.id, command.surface)).collect();
        assert_eq!(commands, [("pick", Surface::Action), ("next", Surface::Action), ("previous", Surface::Action)]);
        let shortcuts: Vec<&str> = META.commands.iter().filter_map(|command| command.shortcut).collect();
        assert_eq!(shortcuts, ["Ctrl+Alt+Super+KeyZ", "Ctrl+Alt+Super+ArrowRight", "Ctrl+Alt+Super+ArrowLeft"]);
        for shortcut in shortcuts {
            assert!(shortcut.parse::<global_hotkey::hotkey::HotKey>().is_ok(), "{shortcut}");
        }
    }

    #[test]
    fn defaults_to_what_the_backend_reads_when_nothing_is_saved() {
        let defaults = ["template", "count", "spacing", "drag", "rotate", "across"].map(default_of);
        assert_eq!(defaults, [json!("priorityGrid"), json!(3.0), json!(16.0), json!("shift"), json!(true), json!(true)]);
        assert_eq!(TEMPLATES.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["priorityGrid", "columns", "rows", "grid", "focus"]);
        // Every layout Settings offers is one the backend knows.
        for (id, _) in TEMPLATES.iter().skip(1) {
            assert_ne!(template(Some(&json!(id))), Template::PriorityGrid, "{id}");
        }
        assert_eq!(template(Some(&json!("spiral"))), Template::PriorityGrid);
        assert_eq!(template(None), Template::PriorityGrid);
    }

    #[test]
    fn places_each_zone_by_its_fraction_of_the_screen_with_a_scaled_gap() {
        assert!((half_gap(16.0) - 1.28).abs() < 1e-6);
        let zones = [Frac { x: 0.0, y: 0.0, w: 0.25, h: 1.0 }, Frac { x: 0.25, y: 0.0, w: 0.75, h: 0.5 }];
        // Without spacing, the fractions of the preview itself.
        assert_eq!(preview_zone(&zones[0], (320.0, 180.0), 0.0), (0.0, 0.0, 80.0, 180.0));
        assert_eq!(preview_zone(&zones[1], (320.0, 180.0), 0.0), (80.0, 0.0, 240.0, 90.0));
        // With it, the same gap around the screen and between two zones.
        let (first, second) = (preview_zone(&zones[0], PREVIEW, 25.0), preview_zone(&zones[1], PREVIEW, 25.0));
        let gap = 2.0 * half_gap(25.0);
        assert!((first.0 - gap).abs() < 1e-4 && (first.1 - gap).abs() < 1e-4);
        assert!((second.0 - (first.0 + first.2) - gap).abs() < 1e-4);
        assert!((PREVIEW.0 - (second.0 + second.2) - gap).abs() < 1e-4);
    }

    #[test]
    fn draws_the_layout_the_options_choose() {
        let columns = backend::layout(template(Some(&json!("columns"))), 2, false);
        assert_eq!(columns.len(), 2);
        assert_eq!(backend::layout(template(Some(&json!("columns"))), 4, false).len(), 4);
    }

    #[test]
    fn says_what_the_system_allows() {
        let helper = Helper::of(&Support {
            moves: true,
            drags: true,
            note: Some("Log out and back in to start the helper.".into()),
            install: false,
        });
        assert_eq!((helper.note.as_str(), helper.button()), ("Log out and back in to start the helper.", None));
        let ready = Helper::of(&Support { moves: true, drags: true, note: None, install: false });
        assert_eq!(ready, Helper::default(), "nothing to say, nothing to install");
    }

    #[test]
    fn offers_the_gnome_helper_where_the_desktop_needs_it_and_says_whats_left_once_installed() {
        let mut helper = Helper::of(&Support {
            moves: false,
            drags: false,
            note: Some("GNOME lets no app move other apps' windows.".into()),
            install: true,
        });
        assert_eq!(helper.button(), Some((INSTALL, true)));
        helper.start();
        assert_eq!(helper.button(), Some(("Installing…", false)));
        helper.installed(Ok(()));
        assert_eq!(helper.button(), None);
        assert_eq!(helper.note, "Installed. Log out and back in once: GNOME starts it at login.");
    }

    #[test]
    fn says_why_the_helper_couldnt_be_installed_and_offers_it_again() {
        let mut helper = Helper::of(&Support { moves: false, drags: false, note: Some("Needs GNOME's helper.".into()), install: true });
        helper.start();
        helper.installed(Err("no gsettings".into()));
        assert_eq!(helper.note, "Couldn't install it: no gsettings");
        assert_eq!(helper.button(), Some((INSTALL, true)));
    }
}
