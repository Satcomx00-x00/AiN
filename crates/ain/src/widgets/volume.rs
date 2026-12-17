//! The output and what plays through it: a mixer of the pinned sources (or the default output),
//! each with its level and mute, and a glance that pops up briefly when the volume changes.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ain_core::features::volume::{Output, OutputChanged, Source, SourceKind, SourcesChanged};
use gpui_kit::{
    AnyElement, App, Bounds, Context, DispatchPhase, ElementId, FontWeight, HitboxBehavior, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render, SharedString, StatefulInteractiveElement, Styled, Task,
    WeakEntity, Window, canvas, div, fill, point, prelude::FluentBuilder, px, size,
};
use serde_json::{Value, json};

use crate::{
    app::{self, Ain},
    options::{Field, Kind},
    ui::{self, Look, faded},
    widget::{self, Glance, Meta, Tick, Tone, Widget, mount},
};

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    overview: Some("volume"),
    // The pinned sources ("pinned", a list of names) are chosen in the tab itself, under "Sources".
    options: &[Field::new("popup", "Pop-up on volume changes", Kind::Toggle(true))],
    ..Meta::new(
        "volume",
        "Volume",
        "Volume mixer for outputs and apps.",
        r#"<path d="M2.75 6v4h2.5l3.5 3V3l-3.5 3z" fill="currentColor"/><path d="M11 5.75a3.25 3.25 0 0 1 0 4.5M12.75 4a5.75 5.75 0 0 1 0 8"/>"#,
        |cx| mount(cx, VolumeView::new),
    )
};

pub(crate) const SPEAKER: &str = r#"<path d="M2.75 6v4h2.5l3.5 3V3l-3.5 3z" fill="currentColor"/><path d="M11 5.75a3.25 3.25 0 0 1 0 4.5M12.75 4a5.75 5.75 0 0 1 0 8"/>"#;
pub(crate) const MUTED: &str = r#"<path d="M2.75 6v4h2.5l3.5 3V3l-3.5 3z" fill="currentColor"/><path d="M11 6l3.5 4M14.5 6L11 10"/>"#;
const DEVICE: &str = r#"<rect x="3.5" y="2" width="9" height="12" rx="2"/><circle cx="8" cy="9.5" r="2.25"/><path d="M8 4.75v.01"/>"#;
const APP: &str = r#"<rect x="2.5" y="2.5" width="11" height="11" rx="3"/><path d="M6.5 10.5V6l4-1v4.5"/><circle cx="5.5" cy="10.5" r="1"/><circle cx="9.5" cy="9.5" r="1"/>"#;
const PIN: &str = r#"<path d="M6 2.5h4l-.5 4 2 2v1h-7v-1l2-2z"/><path d="M8 9.5v4"/>"#;
const LIST: &str = r#"<path d="M5.5 4.5h8M5.5 8h8M5.5 11.5h8M2.5 4.5h.01M2.5 8h.01M2.5 11.5h.01"/>"#;

/// How long a volume change shows on the collapsed pill, in ms.
const OSD_MS: u64 = 1600;
/// How often the live meter reads the output's loudness.
const METER: Duration = Duration::from_millis(80);
/// A slider's thumb, across.
pub(crate) const THUMB: f32 = 16.0;
/// A slider's track, tall.
pub(crate) const TRACK: f32 = 6.0;
/// The columns of a mixer row besides the slider: icon, name, value, mute; and the gap between them.
const ICON: f32 = 16.0;
const NAME: f32 = 120.0;
const VALUE: f32 = 34.0;
const MUTE: f32 = 28.0;
const GAP: f32 = 10.0;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

pub fn percent(level: f32) -> String {
    format!("{}%", (level * 100.0).round())
}

/// "SteelSeries Sonar - Gaming (SteelSeries Sonar Virtual Audio Device)" → "SteelSeries Sonar - Gaming".
/// A name that is all parentheses is kept whole.
pub fn short_name(name: &str) -> &str {
    let Some(inside) = name.trim_end().strip_suffix(')') else { return name };
    let Some(open) = inside.rfind('(') else { return name };
    let short = inside[..open].trim_end();
    if inside[open..].contains(')') || short.is_empty() { name } else { short }
}

/// Widens the pill into a level bar briefly after a change, like the OS volume pop-up.
pub fn volume_glance(output: Option<&Output>, changed_at: Option<u64>, now: u64) -> Option<Glance> {
    let (output, changed_at) = (output?, changed_at?);
    if now.saturating_sub(changed_at) >= OSD_MS {
        return None;
    }
    Some(if output.muted {
        Glance { level: Some(0.0), tone: Some(Tone::Muted), wide: true, ..Glance::text("Muted") }
    } else {
        Glance { level: Some(output.level), wide: true, ..Glance::text(percent(output.level)) }
    })
}

/// Whether the output's level or mute changed: a first reading, or losing the output, is no change.
pub fn changed(before: Option<&Output>, after: Option<&Output>) -> bool {
    matches!((before, after), (Some(before), Some(after)) if before.level != after.level || before.muted != after.muted)
}

/// Sources to show: the pinned ones that exist, in pin order; with no pins, the default output.
pub fn shown<'a>(sources: &'a [Source], pinned: &[String]) -> Vec<&'a Source> {
    // When two sources share a short name, the later one answers to it.
    let picked: Vec<&Source> =
        pinned.iter().filter_map(|name| sources.iter().rev().find(|source| short_name(&source.name) == name)).collect();
    if picked.is_empty() { sources.iter().filter(|source| source.default).collect() } else { picked }
}

/// Pins or unpins a source by its short name.
pub fn toggle_pin(pinned: &[String], name: &str) -> Vec<String> {
    if pinned.iter().any(|pin| pin == name) {
        pinned.iter().filter(|pin| *pin != name).cloned().collect()
    } else {
        pinned.iter().cloned().chain([name.to_string()]).collect()
    }
}

/// The pinned sources' short names, as saved.
pub(crate) fn pinned(cx: &App) -> Vec<String> {
    let saved = cx.global::<Ain>().settings.option(META.id, "pinned").and_then(Value::as_array);
    saved.map(|names| names.iter().filter_map(|name| name.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// The level (0–1, in whole percent) a slider `width` px wide takes when pressed `x` px from its
/// left edge. The thumb stays inside the track, so its center travels half a thumb less on each side.
pub fn level_at(x: f32, width: f32) -> f32 {
    let travel = (width - THUMB).max(1.0);
    (((x - THUMB / 2.0) / travel).clamp(0.0, 1.0) * 100.0).round() / 100.0
}

/// Where the center of a slider's thumb sits for a level, in px from the slider's left edge.
pub fn thumb_at(level: f32, width: f32) -> f32 {
    THUMB / 2.0 + level.clamp(0.0, 1.0) * (width - THUMB).max(0.0)
}

/// A slider being dragged: it shows where the pointer holds it, whatever the system reports meanwhile.
#[derive(Debug, Clone, PartialEq)]
struct Drag {
    source: String,
    level: f32,
}

pub struct VolumeView {
    output: Option<Output>,
    sources: Vec<Source>,
    /// When the output last changed, in Unix ms: the glance shows for a moment after.
    changed_at: Option<u64>,
    /// Redraws the pill when the glance's moment is over.
    glance_end: Option<Task<()>>,
    /// Choosing which sources to pin, rather than mixing them.
    picking: bool,
    drag: Option<Drag>,
    /// Loudness of the default output right now, 0–1.
    peak: f32,
    /// Reads the loudness while the mixer is on screen.
    meter: Option<Task<()>>,
}

impl VolumeView {
    fn new(cx: &mut Context<Self>) -> Self {
        let volume = &cx.global::<Ain>().services.volume;
        let view = Self {
            output: volume.state(),
            sources: volume.sources(),
            changed_at: None,
            glance_end: None,
            picking: false,
            drag: None,
            peak: 0.0,
            meter: None,
        };
        widget::follow::<OutputChanged, _>(cx, |view, OutputChanged(output), cx| {
            if changed(view.output.as_ref(), output.as_ref()) {
                view.changed_at = Some(now_ms());
                // The island asks for the glance again once its time is up.
                view.glance_end = Some(cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(Duration::from_millis(OSD_MS + 20)).await;
                    let _ = view.update(cx, |_, cx| cx.notify());
                }));
            }
            view.output = output;
            cx.notify();
        });
        widget::follow::<SourcesChanged, _>(cx, |view, SourcesChanged(sources), cx| {
            view.sources = sources;
            cx.notify();
        });
        view
    }

    /// Starts or stops the live meter.
    fn meter(&mut self, on: bool, cx: &mut Context<Self>) {
        if !on {
            if self.meter.take().is_some() {
                self.peak = 0.0;
            }
            return;
        }
        if self.meter.is_some() {
            return;
        }
        let services = cx.global::<Ain>().services.clone();
        self.meter = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(METER).await;
                // Whole percent, so a steady sound doesn't redraw.
                let peak = (services.volume.peak().clamp(0.0, 1.0) * 100.0).round() / 100.0;
                let alive = view.update(cx, |view, cx| {
                    if view.peak != peak {
                        view.peak = peak;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    return;
                }
            }
        }));
    }

    fn pick(&mut self, picking: bool, cx: &mut Context<Self>) {
        self.picking = picking;
        self.drag = None;
        self.meter(!picking, cx);
        cx.notify();
    }

    /// Holds a source's slider at `level` and sets its volume, if that moved it.
    fn drag(&mut self, source: &str, level: f32, cx: &mut Context<Self>) {
        let drag = Drag { source: source.to_string(), level };
        if self.drag.as_ref() == Some(&drag) {
            return;
        }
        // A refused change (the device just went away) shows when the sources are next read.
        let _ = cx.global::<Ain>().services.volume.set_level(Some(drag.source.clone()), level);
        // Shown at once, so the slider doesn't jump back when released before the system reports.
        if let Some(held) = self.sources.iter_mut().find(|held| held.id == source) {
            held.level = level;
        }
        self.drag = Some(drag);
        cx.notify();
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    /// One mixer row: icon, name, slider, value, mute; under the default output's, the live meter.
    fn row(&self, source: &Source, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let held = self.drag.as_ref().filter(|drag| drag.source == source.id).map(|drag| drag.level);
        let level = held.unwrap_or(source.level);
        let value = if source.muted && held.is_none() { "Off".to_string() } else { percent(level) };
        let (id, muted, hover) = (source.id.clone(), source.muted, look.hover);
        let mute = div()
            .id(ElementId::Name(format!("mute:{id}").into()))
            .size(px(MUTE))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .cursor_pointer()
            .hover(move |button| button.bg(hover))
            .child(ui::icon(if muted { MUTED } else { SPEAKER }).text_color(if muted { look.hot } else { look.muted }))
            .on_click(cx.listener(move |_, _, _, cx| {
                // As for a level: a refusal shows when the sources are next read.
                let _ = cx.global::<Ain>().services.volume.set_muted(Some(id.clone()), !muted);
            }));
        let main = div()
            .flex()
            .items_center()
            .gap(px(GAP))
            .min_h(px(30.0))
            .child(ui::icon(if source.kind == SourceKind::Device { DEVICE } else { APP }).size(px(ICON)).text_color(look.muted))
            .child(
                div()
                    .w(px(NAME))
                    .flex_none()
                    .truncate()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .child(SharedString::from(short_name(&source.name).to_string())),
            )
            .child(div().flex_1().min_w_0().h(px(THUMB)).opacity(if muted { 0.4 } else { 1.0 }).child(slider(
                source.id.clone(),
                level,
                held.is_some(),
                look,
                cx.weak_entity(),
            )))
            .child(
                div()
                    .w(px(VALUE))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .text_size(px(11.5))
                    .text_color(look.muted)
                    .child(SharedString::from(value)),
            )
            .child(mute);
        div()
            .flex_none()
            .flex()
            .flex_col()
            .child(main)
            .children(source.default.then(|| {
                // Its color marks the loudness: quiet, loud, clipping.
                let loud = if self.peak >= 0.9 {
                    look.hot
                } else if self.peak >= 0.7 {
                    look.warn
                } else {
                    look.ok
                };
                div()
                    .ml(px(ICON + NAME + 2.0 * GAP))
                    .mr(px(VALUE + MUTE + 2.0 * GAP))
                    .mt(px(-5.0))
                    .mb(px(4.0))
                    .child(ui::bar(self.peak, 3.0, loud, look))
            }))
            .into_any_element()
    }

    /// One line of the list of sources: pressed to pin it or to let it go.
    fn choice(&self, source: &Source, is_pinned: bool, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let short = short_name(&source.name).to_string();
        let (hover, name) = (look.hover, SharedString::from(short.clone()));
        div()
            .id(ElementId::Name(format!("pick:{}", source.id).into()))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(GAP))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(9.0))
            .cursor_pointer()
            // Tinted while pinned, lit under the pointer otherwise.
            .map(|line| if is_pinned { line.bg(faded(look.palette.accent, 0.18)) } else { line.hover(move |line| line.bg(hover)) })
            .child(ui::icon(if source.kind == SourceKind::Device { DEVICE } else { APP }).size(px(ICON)).text_color(look.muted))
            .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).child(name))
            // A dot for an app that is making sound.
            .children((source.kind == SourceKind::App && source.active).then(|| div().size(px(6.0)).flex_none().rounded_full().bg(look.ok)))
            .child(ui::icon(PIN).size(px(ICON)).text_color(if is_pinned { look.fg } else { look.fg.opacity(0.25) }))
            .on_click(cx.listener(move |_, _, _, cx| {
                let next = toggle_pin(&pinned(cx), &short);
                app::save(cx, |settings| settings.set_option(META.id, "pinned", json!(next)));
                cx.notify();
            }))
            .into_any_element()
    }
}

/// A slider for one source: a track filled up to a thumb. Pressing it sets the level, and
/// dragging follows the pointer wherever it goes in the window, until the button is released.
fn slider(source: String, level: f32, held: bool, look: &Look, view: WeakEntity<VolumeView>) -> impl IntoElement {
    let (fg, track) = (look.fg, look.track);
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds: Bounds<Pixels>, hitbox, window, _| {
            let width = f32::from(bounds.size.width);
            let top = bounds.origin.y + (bounds.size.height - px(TRACK)) / 2.0;
            let thumb = thumb_at(level, width);
            let bar = |length: f32| Bounds::new(point(bounds.origin.x, top), size(px(length), px(TRACK)));
            window.paint_quad(fill(bar(width), track).corner_radii(px(TRACK / 2.0)));
            window.paint_quad(fill(bar(thumb), fg).corner_radii(px(TRACK / 2.0)));
            let knob = Bounds::new(
                point(bounds.origin.x + px(thumb - THUMB / 2.0), bounds.origin.y + (bounds.size.height - px(THUMB)) / 2.0),
                size(px(THUMB), px(THUMB)),
            );
            window.paint_quad(fill(knob, fg).corner_radii(px(THUMB / 2.0)));

            let level_under = move |position: gpui_kit::Point<Pixels>| level_at(f32::from(position.x - bounds.origin.x), width);
            window.on_mouse_event({
                let (view, source) = (view.clone(), source.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                        let _ = view.update(cx, |view, cx| view.drag(&source, level_under(event.position), cx));
                    }
                }
            });
            if !held {
                return;
            }
            window.on_mouse_event({
                let (view, source) = (view.clone(), source.clone());
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let _ = view.update(cx, |view, cx| {
                        // The button may have been released outside the window, where no one said so.
                        if event.pressed_button == Some(MouseButton::Left) {
                            view.drag(&source, level_under(event.position), cx);
                        } else {
                            view.release(cx);
                        }
                    });
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    let _ = view.update(cx, |view, cx| view.release(cx));
                }
            });
        },
    )
    .size_full()
}

impl Widget for VolumeView {
    fn glance(&self, now: u64, cx: &App) -> Option<Glance> {
        if !cx.global::<Ain>().settings.flag(META.id, "popup", true) {
            return None;
        }
        volume_glance(self.output.as_ref(), self.changed_at, now)
    }

    fn tick(&mut self, tick: Tick, cx: &mut Context<Self>) {
        // The list of sources and a held slider don't outlive the tab being on screen.
        if !tick.visible {
            self.picking = false;
            self.drag = None;
        }
        self.meter(tick.visible && !self.picking, cx);
        if tick.visible {
            cx.global::<Ain>().services.volume.watch();
        }
        // Pins can also change from Settings: redraw while on screen.
        if tick.visible {
            cx.notify();
        }
    }
}

impl Render for VolumeView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        if self.sources.is_empty() && self.output.is_none() {
            return div().flex().justify_center().text_size(px(12.0)).text_color(look.muted).child("No audio output");
        }
        let (picking, hover, fg) = (self.picking, look.hover, look.fg);
        let switcher = div()
            .id("switch")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .px(px(8.0))
            .py(px(2.0))
            .rounded(px(8.0))
            .text_size(px(11.5))
            .text_color(look.muted)
            .cursor_pointer()
            .hover(move |button| button.bg(hover).text_color(fg))
            .children((!picking).then(|| ui::icon(LIST).text_color(look.muted)))
            .child(if picking { "Done" } else { "Sources" })
            .on_click(cx.listener(move |view, _, _, cx| view.pick(!picking, cx)));
        let pins = pinned(cx);
        let list = div().id("sources").flex_1().min_h_0().flex().flex_col().gap(px(2.0)).overflow_y_scroll();
        let list = if picking {
            let lines: Vec<_> = self
                .sources
                .iter()
                .map(|source| self.choice(source, pins.iter().any(|pin| pin == short_name(&source.name)), &look, cx))
                .collect();
            list.children(lines)
        } else {
            let rows: Vec<_> = shown(&self.sources, &pins).into_iter().map(|source| self.row(source, &look, cx)).collect();
            list.children(rows)
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .child(ui::eyebrow(if picking { "PIN SOURCES" } else { "VOLUME" }, &look))
                    .child(switcher),
            )
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(name: &str) -> Source {
        Source {
            id: format!("device:{name}"),
            kind: SourceKind::Device,
            name: name.into(),
            level: 0.5,
            muted: false,
            default: false,
            active: true,
        }
    }

    fn speakers() -> Source {
        Source { default: true, level: 0.62, ..source("Speakers (Realtek Audio)") }
    }

    fn spotify() -> Source {
        Source { id: "app:spotify".into(), kind: SourceKind::App, level: 0.8, ..source("Spotify") }
    }

    fn output(level: f32, muted: bool) -> Output {
        Output { level, muted, device: "Speakers".into() }
    }

    fn names(sources: &[&Source]) -> Vec<String> {
        sources.iter().map(|source| short_name(&source.name).to_string()).collect()
    }

    #[test]
    fn shows_a_level_in_whole_percent() {
        assert_eq!(percent(0.62), "62%");
        assert_eq!(percent(0.0), "0%");
        assert_eq!(percent(1.0), "100%");
        assert_eq!(percent(0.296), "30%");
    }

    #[test]
    fn drops_the_device_in_parentheses_from_a_name() {
        assert_eq!(short_name("SteelSeries Sonar - Gaming (SteelSeries Sonar Virtual Audio Device)"), "SteelSeries Sonar - Gaming");
        assert_eq!(short_name("Speakers (Realtek Audio)"), "Speakers");
        assert_eq!(short_name("Speakers (Realtek Audio) "), "Speakers");
        assert_eq!(short_name("Spotify"), "Spotify");
        // Only the last pair goes, and only when it closes the name.
        assert_eq!(short_name("Headset (2) (USB Audio)"), "Headset (2)");
        assert_eq!(short_name("Line (in) 2"), "Line (in) 2");
        assert_eq!(short_name("Odd (a) b)"), "Odd (a) b)");
    }

    #[test]
    fn keeps_a_name_that_is_all_parentheses() {
        assert_eq!(short_name("(Default)"), "(Default)");
    }

    #[test]
    fn pops_up_briefly_after_a_change() {
        let out = output(0.62, false);
        let glance = volume_glance(Some(&out), Some(1000), 1500).unwrap();
        assert_eq!((glance.text.as_ref(), glance.level, glance.tone, glance.wide), ("62%", Some(0.62), None, true));
        assert_eq!(volume_glance(Some(&out), Some(1000), 1000 + OSD_MS - 1).map(|glance| glance.wide), Some(true));
        assert_eq!(volume_glance(Some(&out), Some(1000), 1000 + OSD_MS), None);
        // Nothing changed yet, or no output at all: nothing to say.
        assert_eq!(volume_glance(Some(&out), None, 1500), None);
        assert_eq!(volume_glance(None, Some(1000), 1500), None);
    }

    #[test]
    fn a_muted_output_pops_up_as_muted() {
        let glance = volume_glance(Some(&output(0.62, true)), Some(1000), 1001).unwrap();
        assert_eq!((glance.text.as_ref(), glance.level, glance.tone, glance.wide), ("Muted", Some(0.0), Some(Tone::Muted), true));
    }

    #[test]
    fn only_a_new_level_or_mute_counts_as_a_change() {
        let before = output(0.5, false);
        assert!(changed(Some(&before), Some(&output(0.7, false))));
        assert!(changed(Some(&before), Some(&output(0.5, true))));
        assert!(!changed(Some(&before), Some(&Output { device: "Headset".into(), ..before.clone() })));
        // The first reading, and an output going away, are not volume changes.
        assert!(!changed(None, Some(&before)));
        assert!(!changed(Some(&before), None));
    }

    #[test]
    fn shows_the_default_output_until_sources_are_pinned() {
        let sources = [speakers(), spotify()];
        assert_eq!(names(&shown(&sources, &[])), ["Speakers"]);
        assert_eq!(names(&shown(&sources, &["Spotify".into()])), ["Spotify"]);
        // In pin order, whatever order the system lists them in.
        assert_eq!(names(&shown(&sources, &["Spotify".into(), "Speakers".into()])), ["Spotify", "Speakers"]);
        // A pinned source that isn't there is skipped; with none left, the default output is back.
        assert_eq!(names(&shown(&sources, &["Gone".into(), "Spotify".into()])), ["Spotify"]);
        assert_eq!(names(&shown(&sources, &["Gone".into()])), ["Speakers"]);
        assert!(shown(&[], &[]).is_empty());
    }

    #[test]
    fn pins_and_unpins_a_source_by_name() {
        assert_eq!(toggle_pin(&[], "Spotify"), ["Spotify"]);
        assert_eq!(toggle_pin(&["Speakers".into()], "Spotify"), ["Speakers", "Spotify"]);
        assert_eq!(toggle_pin(&["Speakers".into(), "Spotify".into()], "Speakers"), ["Spotify"]);
    }

    #[test]
    fn a_slider_reads_the_level_under_the_pointer() {
        // 116 px wide: the thumb's center travels from 8 to 108.
        assert_eq!(level_at(8.0, 116.0), 0.0);
        assert_eq!(level_at(38.0, 116.0), 0.3);
        assert_eq!(level_at(108.0, 116.0), 1.0);
        // Past either end, and for a slider too narrow to move, it stays in range.
        assert_eq!(level_at(-40.0, 116.0), 0.0);
        assert_eq!(level_at(900.0, 116.0), 1.0);
        assert_eq!(level_at(5.0, 10.0), 0.0);
        // The thumb sits where a press there would put it.
        assert!((thumb_at(0.3, 116.0) - 38.0).abs() < 1e-3);
        assert_eq!(thumb_at(0.0, 116.0), 8.0);
        assert_eq!(thumb_at(7.0, 116.0), 108.0);
    }
}
