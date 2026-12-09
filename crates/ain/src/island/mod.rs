//! The island: places the widgets per the settings, runs the one-second beat, and folds and
//! unfolds between the pill and its panel.

mod native;

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::{
    AnyElement, App, AppContext, Context, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Task, TaskExt, Window, div, prelude::FluentBuilder, px,
};

use self::native::Native;
use crate::{
    app::Ain,
    config::Settings,
    draw,
    geometry::{self, DEFAULT_HARDWARE, Hardware, Pill, Size, frame, panel_height, pill_of, size, size_for},
    motion::{SETTLE, SPRING, Tween},
    ui::{self, color, faded, mix},
    widget::{self, Glance, Mark, Meta, Mounted, Tick, Tone},
};

/// Lucide's "settings" cog (ISC), scaled from its 24 grid.
const GEAR: &str = r#"<g transform="scale(0.6667)" stroke-width="2.25"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></g>"#;
const POWER: &str = r#"<path d="M8 2v6"/><path d="M4.6 4.2a5.25 5.25 0 1 0 6.8 0"/>"#;

/// The window: big enough for the widest pill with the tallest panel, so it never resizes.
const CANVAS: Size = size(840.0, 404.0);
const FOLD: Duration = Duration::from_millis(500);
const UNFOLD: Duration = Duration::from_millis(560);
/// Padding around the open panel, and the gap between its rows.
const PAD: f32 = 16.0;
const GAP: f32 = 12.0;

struct Slot {
    meta: &'static Meta,
    widget: Box<dyn Mounted>,
    _changed: Subscription,
}

/// What a glance spot shows, and which widget says it.
type Shown = Option<(&'static str, Glance)>;

pub struct Island {
    native: Native,
    hardware: Hardware,
    /// Every widget the layout places, set up once.
    mounted: Vec<Slot>,
    open: bool,
    /// The tab shown when open.
    tab: Option<&'static str>,
    left: Shown,
    right: Shown,
    /// A glance asks for attention.
    alert: bool,
    /// A glance widens the folded pill into a live activity.
    wide: bool,
    /// The tint of whatever is in focus.
    ambient: Option<u32>,
    shape: Tween,
    /// The pending open or close, after its hover delay.
    intent: Option<Task<()>>,
    _tasks: Vec<Task<()>>,
    _settings: Subscription,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The folded size a style gives the pill.
pub fn folded(style: &str, pill: Pill) -> Size {
    let whole = size(pill.width, pill.height);
    if pill.has_notch {
        // Behind a hardware notch a tab or a strip wouldn't show: there it stays a pill.
        return whole;
    }
    match style {
        "solo" => size((pill.width * 0.7).round(), pill.height),
        "stub" => size((56.0 * pill.scale).round(), (14.0 * pill.scale).round().max(6.0)),
        "sliver" => size((pill.width * 0.7).round(), (6.0 * pill.scale).round().max(3.0)),
        _ => whole,
    }
}

/// Whether a live activity may widen this style: those without text stay as they are.
fn widens(style: &str) -> bool {
    !matches!(style, "stub" | "sliver")
}

impl Island {
    /// Opens the island's window.
    pub fn open(cx: &mut App) {
        let options = native::options(cx, CANVAS);
        cx.open_window(options, |window, cx| cx.new(|cx| Self::new(window, cx))).detach_and_log_err(cx);
    }

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let native = Native::attach(window, CANVAS);
        let mut tasks = vec![cx.spawn(async move |this, cx| {
            // One beat per wall-clock second, just after it turns, so clocks flip on time.
            loop {
                let wait = 1000 - (now_ms() % 1000) + 8;
                cx.background_executor().timer(Duration::from_millis(wait)).await;
                if this.update(cx, |island, cx| island.beat(cx)).is_err() {
                    return;
                }
            }
        })];
        if let Some(hover) = native.hover.clone() {
            tasks.push(cx.spawn(async move |this, cx| {
                while let Ok(over) = hover.recv().await {
                    if this.update(cx, |island, cx| island.hover(over, cx)).is_err() {
                        return;
                    }
                }
            }));
        }
        let mut island = Self {
            native,
            hardware: DEFAULT_HARDWARE,
            mounted: Vec::new(),
            open: false,
            tab: None,
            left: None,
            right: None,
            alert: false,
            wide: false,
            ambient: None,
            shape: Tween::at_rest(size(0.0, 0.0)),
            intent: None,
            _tasks: tasks,
            _settings: cx.observe_global::<Ain>(|island, cx| island.configure(cx)),
        };
        island.configure(cx);
        island.shape = Tween::at_rest(island.target(cx));
        island
    }

    /// Follows the settings: sets up newly placed widgets (those already set up keep their state)
    /// and drops the ones no longer placed.
    fn configure(&mut self, cx: &mut Context<Self>) {
        let placed = cx.global::<Ain>().settings.layout.placed();
        self.mounted.retain(|slot| placed.iter().any(|id| id == slot.meta.id));
        for meta in widget::CATALOGUE {
            if placed.iter().any(|id| id == meta.id) && !self.mounted.iter().any(|slot| slot.meta.id == meta.id) {
                let widget = (meta.mount)(cx);
                let island = cx.entity().downgrade();
                let changed = widget.on_change(cx, Box::new(move |cx| _ = island.update(cx, |island, cx| island.refresh(cx))));
                self.mounted.push(Slot { meta, widget, _changed: changed });
            }
        }
        let tabs = self.tabs(&cx.global::<Ain>().settings);
        if !self.tab.is_some_and(|tab| tabs.contains(&tab)) {
            self.tab = tabs.first().copied();
        }
        self.refresh(cx);
    }

    fn slot(&self, id: &str) -> Option<&Slot> {
        self.mounted.iter().find(|slot| slot.meta.id == id)
    }

    /// The tabs to show, in the layout's order.
    fn tabs(&self, settings: &Settings) -> Vec<&'static str> {
        settings.layout.tabs.iter().filter_map(|id| self.slot(id)).filter(|slot| slot.meta.tab).map(|slot| slot.meta.id).collect()
    }

    /// The first widget in a priority list that has something to say, and what it says.
    fn pick(&self, spot: &[String], now: u64, cx: &App) -> Shown {
        spot.iter()
            .filter_map(|id| self.slot(id))
            .filter(|slot| slot.meta.glance)
            .find_map(|slot| slot.widget.glance(now, cx).map(|glance| (slot.meta.id, glance)))
    }

    fn beat(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        for slot in &self.mounted {
            slot.widget.tick(Tick { now, visible: self.open && self.tab == Some(slot.meta.id) }, cx);
        }
        self.refresh(cx);
    }

    /// Reads what the widgets say now, and redraws.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        let layout = cx.global::<Ain>().settings.layout.clone();
        self.left = self.pick(&layout.glance.left, now, cx);
        self.right = self.pick(&layout.glance.right, now, cx);
        let spots = [&self.left, &self.right];
        self.alert = self.mounted.iter().any(|slot| slot.widget.glance(now, cx).is_some_and(|glance| glance.tone == Some(Tone::Alert)));
        self.wide = spots.iter().any(|shown| shown.as_ref().is_some_and(|(_, glance)| glance.wide));
        // Tint follows what's in focus: the open tab, or whoever speaks on the collapsed pill.
        let focus = if self.open { self.tab } else { self.right.as_ref().or(self.left.as_ref()).map(|(id, _)| *id) };
        self.ambient = focus.and_then(|id| self.slot(id)).and_then(|slot| slot.widget.ambient(cx));
        self.reshape(cx);
        cx.notify();
    }

    /// The pill at the chosen size, and the size its style folds to.
    fn pill(&self, settings: &Settings) -> (Pill, Size) {
        let general = &settings.general;
        let hardware = if self.hardware.has_notch { self.hardware } else { Hardware { width: general.pill_width as f32, ..self.hardware } };
        let pill = pill_of(hardware, general.pill_size);
        (pill, folded(&general.style, pill))
    }

    /// The size the island should have now.
    fn target(&self, cx: &App) -> Size {
        let settings = &cx.global::<Ain>().settings;
        let (pill, folded) = self.pill(settings);
        if self.open {
            // Open, the row is at least as tall as the pill, so the panel sits the same under every style.
            let row = size(folded.width, folded.height.max(pill.height));
            let asked = self.tab.and_then(|id| self.slot(id)).and_then(|slot| slot.meta.panel_height);
            return size_for(true, row, false, 1.0, panel_height(asked));
        }
        size_for(false, folded, self.wide && widens(&settings.general.style), pill.scale, geometry::EXPANDED.height)
    }

    /// Heads for the size the island should have, if that changed.
    fn reshape(&mut self, cx: &App) {
        let target = self.target(cx);
        if target == self.shape.target() {
            return;
        }
        // Opening and live activities land with a little bounce; folding back just settles.
        let (duration, easing) = if self.open {
            (UNFOLD, SPRING)
        } else if self.wide {
            (FOLD, SPRING)
        } else {
            (FOLD, SETTLE)
        };
        self.shape.go(target, duration, easing, Instant::now());
    }

    fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.intent = None;
        if open == self.open {
            return;
        }
        self.open = open;
        if open {
            // Opening on an alerting tab: the island opens to that tab's panel.
            let now = now_ms();
            let alerting =
                self.mounted.iter().find(|slot| slot.widget.glance(now, cx).is_some_and(|glance| glance.tone == Some(Tone::Alert)));
            if let Some(slot) = alerting.filter(|slot| slot.meta.tab) {
                self.tab = Some(slot.meta.id);
            }
        }
        self.beat(cx);
    }

    /// The pointer came over the island or left it: open or close after the chosen delay, so
    /// passing the cursor by doesn't pop it and brief exits don't collapse it.
    fn hover(&mut self, over: bool, cx: &mut Context<Self>) {
        let general = &cx.global::<Ain>().settings.general;
        let delay = match (over, self.open) {
            (true, true) => 0,
            (true, false) => general.open_delay,
            (false, _) => general.close_delay,
        };
        self.intent = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(u64::from(delay))).await;
            let _ = this.update(cx, |island, cx| island.set_open(over, cx));
        }));
    }

    fn select(&mut self, tab: &'static str, cx: &mut Context<Self>) {
        self.tab = Some(tab);
        self.beat(cx);
    }
}

/// How the island is drawn right now.
struct Look {
    fg: Hsla,
    muted: Hsla,
    accent: Hsla,
    done: Hsla,
    hot: Hsla,
    track: Hsla,
    /// The pill size's content scale, and the text scale that follows it less steeply.
    scale: f32,
    text: f32,
}

fn mark(kind: Mark, look: &Look) -> AnyElement {
    let dot = |fill: Hsla| div().size(px(7.0 * look.text)).rounded_full().bg(fill).into_any_element();
    match kind {
        Mark::Mic => dot(look.done),
        Mark::Camera => dot(color(0x30d158)),
        Mark::Rec => dot(look.hot),
        Mark::Eq => div()
            .flex()
            .items_end()
            .gap(px(1.5 * look.text))
            .h(px(11.0 * look.text))
            .children(
                [0.55, 1.0, 0.7]
                    .map(|height| div().w(px(2.5 * look.text)).h(px(11.0 * look.text * height)).rounded(px(1.0)).bg(look.accent)),
            )
            .into_any_element(),
    }
}

/// One glance spot on the collapsed pill: optional mark, ring, sparkline or level bar, then text.
fn glance(shown: Option<&Glance>, look: &Look) -> impl IntoElement {
    let mini = 16.0 * look.text;
    let tone = shown.and_then(|glance| glance.tone);
    let (text, fill) = match tone {
        Some(Tone::Alert) => (look.done, look.done),
        Some(Tone::Muted) => (look.muted, look.muted),
        None => (look.fg, look.accent),
    };
    div().flex().items_center().gap(px(6.0 * look.scale)).text_color(text).when_some(shown, |row, glance| {
        row.children(glance.mark.map(|kind| mark(kind, look)))
            .children(glance.progress.map(|progress| draw::ring(progress, mini - 2.0, 2.5 * look.text, look.track, fill)))
            .children(glance.spark.clone().map(|values| draw::sparkline(values, mini * 1.5, mini * 0.75, 12, look.accent)))
            .children(glance.level.map(|level| {
                let bar = if tone == Some(Tone::Muted) { look.muted } else { look.fg };
                div()
                    .w(px(64.0 * look.scale))
                    .h(px(4.0 * look.scale))
                    .rounded(px(2.0 * look.scale))
                    .bg(look.track)
                    .overflow_hidden()
                    .child(div().h_full().w(gpui_kit::relative(level.clamp(0.0, 1.0))).bg(bar))
            }))
            .when(!glance.text.is_empty(), |row| row.child(glance.text.clone()))
    })
}

/// A glance for styles with room for one: an alert, then a live activity, then the right spot, then the left.
fn lead<'a>(left: &'a Shown, right: &'a Shown) -> Option<&'a Glance> {
    let all: Vec<&Glance> = [right, left].into_iter().flatten().map(|(_, glance)| glance).collect();
    all.iter().find(|glance| glance.tone == Some(Tone::Alert)).or_else(|| all.iter().find(|glance| glance.wide)).or(all.first()).copied()
}

impl Render for Island {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let shape = self.shape.now(now);
        if self.shape.moving(now) {
            window.request_animation_frame();
        }
        let ain = cx.global::<Ain>();
        let (palette, settings) = (ain.palette, &ain.settings);
        let (pill, folded) = self.pill(settings);
        // The input region covers the island on its way out, and still on its way back in.
        let target = self.shape.target();
        let reach = size(shape.width.max(target.width), shape.height.max(target.height));
        self.native.set_region(window, frame(reach, self.open, pill.scale));

        let curve = settings.general.pill_curve as f32 / 100.0;
        let look = Look {
            fg: color(palette.fg),
            muted: mix(palette.fg, palette.bg, 0.55),
            accent: color(self.ambient.unwrap_or(palette.accent)),
            done: color(palette.done),
            hot: color(palette.hot),
            track: faded(palette.fg, 0.10),
            scale: pill.scale,
            text: 0.4 + 0.6 * pill.scale,
        };
        // How far the island is unfolded, 0–1: the panel fades in with it.
        let rest = folded.height;
        let unfolded = ((shape.height - rest) / (panel_height(None)).max(1.0)).clamp(0.0, 1.0);
        let radius = (shape.height / 2.0 * curve).min(28.0 * curve + (1.0 - unfolded) * shape.height);
        let row = if self.open { folded.height.max(pill.height) } else { folded.height };
        let style = settings.general.style.as_str();

        let folded_row = div()
            .flex_none()
            .h(px(row))
            .flex()
            .items_center()
            .px(px(row / 2.0))
            .gap(px(8.0 * look.scale))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(13.0 * look.text))
            .map(|row| match style {
                "solo" => row.justify_center().child(glance(lead(&self.left, &self.right), &look)),
                "stub" | "sliver" => row.justify_center(),
                _ => row
                    .justify_between()
                    .child(glance(self.left.as_ref().map(|(_, glance)| glance), &look))
                    .child(glance(self.right.as_ref().map(|(_, glance)| glance), &look)),
            });

        let tabs = self.tabs(settings);
        let panel_width = self.target(cx).width.max(geometry::EXPANDED.width);
        let inner = (28.0 * curve - PAD).max(4.0);
        let head = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().flex_1().min_w_0().flex().p(px(3.0)).rounded(px(inner)).bg(faded(palette.fg, 0.06)).children(tabs.iter().map(
                |&id| {
                    let selected = self.tab == Some(id);
                    div()
                        .id(id)
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .py(px(5.0))
                        .rounded(px((inner - 3.0).max(2.0)))
                        .cursor_pointer()
                        .when(selected, |tab| tab.bg(faded(palette.fg, 0.12)))
                        .on_click(cx.listener(move |island, _, _, cx| island.select(id, cx)))
                        .children(widget::by_id(id).map(|meta| ui::icon(meta.icon).text_color(if selected { look.fg } else { look.muted })))
                },
            )))
            .child(
                div()
                    .id("settings")
                    .size(px(32.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(inner))
                    .bg(faded(palette.fg, 0.06))
                    .cursor_pointer()
                    .hover(|gear| gear.bg(faded(palette.fg, 0.10)))
                    .child(ui::icon(GEAR).text_color(look.muted)),
            )
            .child(
                div()
                    .id("quit")
                    .size(px(32.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(inner))
                    .bg(faded(palette.fg, 0.06))
                    .cursor_pointer()
                    .hover(|power| power.bg(color(palette.hot)))
                    .on_click(|_, _, cx| cx.quit())
                    .child(ui::icon(POWER).text_color(look.muted)),
            );
        let content = self.tab.and_then(|id| self.slot(id)).map(|slot| slot.widget.view());
        let panel = div().flex_none().w(px(panel_width)).h(px((shape.height - row).max(0.0))).overflow_hidden().opacity(unfolded).child(
            div()
                .w(px(panel_width))
                .h(px(self.target(cx).height - row))
                .flex()
                .flex_col()
                .gap(px(GAP))
                .px(px(PAD))
                .pb(px(PAD))
                .text_size(px(13.0))
                .child(head)
                .child(div().flex_1().min_h_0().flex().flex_col().justify_center().children(content)),
        );

        div().size_full().flex().justify_center().items_start().font_family(".SystemUIFont").child(
            div()
                .id("island")
                .w(px(shape.width))
                .h(px(shape.height))
                .flex()
                .flex_col()
                .items_center()
                .overflow_hidden()
                .bg(color(palette.bg))
                .text_color(look.fg)
                .rounded_b(px(radius))
                .when(self.native.hover.is_none(), |island| {
                    island.on_hover(cx.listener(|island, over: &bool, _, cx| island.hover(*over, cx)))
                })
                .on_click(cx.listener(|island, _, _, cx| island.set_open(true, cx)))
                .child(folded_row)
                .when(unfolded > 0.0 || self.open, |island| island.child(panel)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PillSize;

    #[test]
    fn each_style_folds_to_its_own_size() {
        let pill = pill_of(DEFAULT_HARDWARE, PillSize::Normal);
        assert_eq!(folded("pill", pill), size(200.0, 32.0));
        assert_eq!(folded("hidden", pill), size(200.0, 32.0));
        assert_eq!(folded("solo", pill), size(140.0, 32.0));
        assert_eq!(folded("stub", pill), size(56.0, 14.0));
        assert_eq!(folded("sliver", pill), size(140.0, 6.0));
        let low = pill_of(DEFAULT_HARDWARE, PillSize::Low);
        assert_eq!(folded("stub", low), size(35.0, 9.0));
        assert_eq!(folded("sliver", low), size(112.0, 4.0));
    }

    #[test]
    fn behind_a_notch_every_style_stays_a_pill() {
        let notch = pill_of(Hardware { width: 180.0, height: 38.0, has_notch: true }, PillSize::Normal);
        for style in ["pill", "solo", "stub", "sliver"] {
            assert_eq!(folded(style, notch), size(308.0, 38.0), "{style}");
        }
    }

    #[test]
    fn the_most_pressing_glance_leads() {
        let quiet = Some(("clock", Glance::text("12:00")));
        let music = Some(("media", Glance { wide: true, ..Glance::text("Song") }));
        let alarm = Some(("timer", Glance { tone: Some(Tone::Alert), ..Glance::text("Done") }));
        assert_eq!(lead(&quiet, &music).map(|g| g.text.as_ref()), Some("Song"));
        assert_eq!(lead(&alarm, &music).map(|g| g.text.as_ref()), Some("Done"));
        assert_eq!(lead(&quiet, &None).map(|g| g.text.as_ref()), Some("12:00"));
        assert_eq!(lead(&None, &None), None);
    }
}
