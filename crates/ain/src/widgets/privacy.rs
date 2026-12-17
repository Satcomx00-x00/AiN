//! Which apps use the microphone and the camera, minus the ones the user ignores.

use ain_core::features::privacy::{Usage, UsageChanged};
use gpui_kit::{App, Context, Hsla, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, px, rgb};
use serde_json::Value;

use crate::{
    app::Ain,
    options::{Field, Kind, listed},
    panel::{PanelBody, PanelCx},
    surfaces::overview::model::privacy_line,
    ui::{self, Look, faded},
    widget::{self, Glance, Mark, Meta, Tick, Widget, mount},
};

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    overview: Some("privacy"),
    options: &[Field::new("ignore", "Ignored apps", Kind::List { placeholder: "App name" })
        .hint("One app name per line: these never show up here.")],
    ..Meta::new(
        "privacy",
        "Mic & camera",
        "Apps using the microphone or camera.",
        r#"<path d="M8 1.75l5 2v4c0 3.1-2.1 5.4-5 6.5-2.9-1.1-5-3.4-5-6.5v-4z"/><circle cx="8" cy="7.25" r="1.5"/>"#,
        |cx| {
            mount(cx, |cx| {
                widget::follow::<UsageChanged, _>(cx, |view: &mut Privacy, event, cx| {
                    view.raw = event.0;
                    cx.notify();
                });
                Privacy { raw: cx.global::<Ain>().services.privacy.state() }
            })
        },
    )
};

/// The longest app name the pill shows whole.
const GLANCE_CHARS: usize = 14;
/// Chips shown per row before the rest fold into "+N".
const CHIPS: usize = 3;
/// Text on a microphone chip and on a camera chip: the row's color, lightened to read on its tint.
const MIC_TEXT: u32 = 0xffc77a;
const CAMERA_TEXT: u32 = 0x8be3a3;

pub struct Privacy {
    /// What the system reports, ignored apps included; `None` where it can't tell.
    raw: Option<Usage>,
}

/// The first few app names, and how many more there are.
pub fn chips_for(names: &[String], max: usize) -> (&[String], usize) {
    (&names[..names.len().min(max)], names.len().saturating_sub(max))
}

/// `usage` without the ignored apps.
pub fn filter(usage: &Usage, ignore: &[String]) -> Usage {
    let kept = |apps: &[String]| apps.iter().filter(|app| !ignore.contains(app)).cloned().collect();
    Usage { mic: kept(&usage.mic), camera: kept(&usage.camera) }
}

/// The ignored apps as stored: a list of names, or the text earlier versions saved, with one name
/// per line or between commas. Names are trimmed, empty ones dropped.
pub fn ignored(stored: Option<&Value>) -> Vec<String> {
    listed(stored)
}

/// Camera wins the mark; the text names the app, or how many there are.
pub fn privacy_glance(usage: Option<&Usage>) -> Option<Glance> {
    let usage = usage?;
    let mut apps: Vec<&String> = Vec::new();
    for app in usage.camera.iter().chain(&usage.mic) {
        if !apps.contains(&app) {
            apps.push(app);
        }
    }
    let only = apps.first()?;
    let text = if apps.len() > 1 {
        format!("{} apps", apps.len())
    } else if only.chars().count() > GLANCE_CHARS {
        format!("{}…", only.chars().take(GLANCE_CHARS - 1).collect::<String>())
    } else {
        only.to_string()
    };
    Some(Glance { mark: Some(if usage.camera.is_empty() { Mark::Mic } else { Mark::Camera }), ..Glance::text(text) })
}

impl Privacy {
    /// Usage without ignored apps, read fresh so option changes apply at once.
    fn usage(&self, cx: &App) -> Option<Usage> {
        let ignore = ignored(cx.global::<Ain>().settings.option(META.id, "ignore"));
        self.raw.as_ref().map(|raw| filter(raw, &ignore))
    }
}

impl Widget for Privacy {
    fn glance(&self, _: u64, cx: &App) -> Option<Glance> {
        privacy_glance(self.usage(cx).as_ref())
    }

    fn tick(&mut self, tick: Tick, cx: &mut Context<Self>) {
        // Nothing to fetch: this only lets a change of the ignored apps show.
        if tick.visible {
            cx.notify();
        }
    }

    /// Who uses the microphone and the camera, in a line; every app the system reports, the
    /// ignored ones too.
    fn panel(&mut self, panel: &mut PanelCx, _: &mut Context<Self>) -> Option<PanelBody> {
        let look = panel.look;
        let Some(usage) = &self.raw else {
            return Some(PanelBody {
                height: 34.0,
                state: None,
                action: None,
                content: div().text_color(look.muted).child("This system doesn't say who uses the microphone").into_any_element(),
            });
        };
        let (line, active) = privacy_line(&usage.mic, &usage.camera);
        let dot = div().mt(px(5.0)).size(px(8.0)).flex_none().rounded_full().bg(if active { look.warn } else { look.track });
        let body = div().h(px(34.0)).flex().items_start().gap(px(10.0)).child(dot).child(
            div().flex_1().min_w_0().line_clamp(2).text_color(if active { look.fg } else { look.muted }).child(SharedString::from(line)),
        );
        Some(PanelBody {
            height: 34.0,
            state: Some(if active { "in use".into() } else { "idle".into() }),
            action: None,
            content: body.into_any_element(),
        })
    }
}

/// One device's row: a dot lit in `tint` while in use, its name, then the apps using it.
fn row(label: &'static str, names: &[String], tint: u32, chip_text: u32, look: &Look) -> impl IntoElement {
    let active = !names.is_empty();
    let chip = |text: String, bg: Hsla, fg: Hsla| {
        div()
            .flex_none()
            .max_w(px(140.0))
            .px(px(9.0))
            .py(px(3.0))
            .rounded_full()
            .text_size(px(12.0))
            .truncate()
            .bg(bg)
            .text_color(fg)
            .child(SharedString::from(text))
    };
    let (shown, more) = chips_for(names, CHIPS);
    let apps = div().flex_1().min_w_0().flex().items_center().gap(px(6.0)).overflow_hidden();
    let apps = if active {
        apps.children(shown.iter().map(|name| chip(name.clone(), faded(tint, 0.16), rgb(chip_text).into())))
            .children((more > 0).then(|| chip(format!("+{more}"), look.faint, look.muted)))
    } else {
        apps.text_color(look.muted).child("Not in use")
    };
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .text_size(px(13.0))
        .child(div().size(px(8.0)).flex_none().rounded_full().bg(if active { ui::color(tint) } else { look.track }))
        .child(ui::eyebrow(label, look).w(px(96.0)).flex_none())
        .child(apps)
}

impl Render for Privacy {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let Some(usage) = self.usage(cx) else {
            return div().flex().justify_center().text_size(px(12.0)).text_color(look.muted).child("Not available on this system");
        };
        div().flex().flex_col().gap(px(12.0)).child(row("MICROPHONE", &usage.mic, look.palette.done, MIC_TEXT, &look)).child(row(
            "CAMERA",
            &usage.camera,
            look.palette.ok,
            CAMERA_TEXT,
            &look,
        ))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn usage(mic: &[&str], camera: &[&str]) -> Usage {
        Usage { mic: names(mic), camera: names(camera) }
    }

    fn said(usage: &Usage) -> Option<(String, Option<Mark>)> {
        privacy_glance(Some(usage)).map(|glance| (glance.text.to_string(), glance.mark))
    }

    #[test]
    fn lists_the_apps_using_each_folding_the_rest_into_a_count() {
        let mic = names(&["Discord", "Zoom", "OBS", "Teams", "Slack"]);
        assert_eq!(chips_for(&mic, CHIPS), (&mic[..3], 2));
        let camera = names(&["Zoom"]);
        assert_eq!(chips_for(&camera, CHIPS), (&camera[..], 0));
        assert_eq!(chips_for(&[], CHIPS), (&[][..], 0));
    }

    #[test]
    fn leaves_out_ignored_apps_on_the_camera_too() {
        let seen = filter(&usage(&["Discord"], &["NVIDIA Broadcast"]), &names(&["NVIDIA Broadcast"]));
        assert_eq!(seen, usage(&["Discord"], &[]));
        assert_eq!(said(&seen), Some(("Discord".into(), Some(Mark::Mic))));
    }

    #[test]
    fn reads_the_ignored_apps_from_a_text_or_a_list() {
        assert_eq!(ignored(Some(&json!(" NVIDIA Broadcast \n\nOBS, Zoom\nOBS"))), names(&["NVIDIA Broadcast", "OBS", "Zoom"]));
        assert_eq!(ignored(Some(&json!(["OBS", " Zoom ", "", 3, "OBS"]))), names(&["OBS", "Zoom"]));
        assert!(ignored(None).is_empty() && ignored(Some(&json!(true))).is_empty());
    }

    #[test]
    fn its_ignored_apps_are_a_list_in_settings() {
        let [field] = META.options else { panic!("one option") };
        assert_eq!((field.key, field.kind), ("ignore", Kind::List { placeholder: "App name" }));
        assert_eq!(ignored(Some(&field.value(Some(&json!(["OBS", " Zoom "]))))), names(&["OBS", "Zoom"]));
    }

    #[test]
    fn says_nothing_when_the_system_cant_tell_or_nothing_is_in_use() {
        assert_eq!(privacy_glance(None), None);
        assert_eq!(privacy_glance(Some(&Usage::default())), None);
    }

    #[test]
    fn the_camera_wins_the_mark_and_several_apps_are_counted_once_each() {
        assert_eq!(said(&usage(&["Zoom"], &["Zoom"])), Some(("Zoom".into(), Some(Mark::Camera))));
        assert_eq!(said(&usage(&["Discord", "Zoom"], &["Zoom"])), Some(("2 apps".into(), Some(Mark::Camera))));
    }

    #[test]
    fn shortens_a_long_app_name() {
        assert_eq!(said(&usage(&["Microsoft Teams (work or school)"], &[])), Some(("Microsoft Tea…".into(), Some(Mark::Mic))));
        assert_eq!(said(&usage(&["Fourteen chars"], &[])), Some(("Fourteen chars".into(), Some(Mark::Mic))));
    }
}
