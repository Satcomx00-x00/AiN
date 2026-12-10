//! The island: places the widgets per the settings, runs the one-second beat, and folds and
//! unfolds between the pill and its panel.

mod bubbles;
mod native;
mod reveal;

use std::{
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, PathBuilder, Render,
    StatefulInteractiveElement, Styled, Subscription, Task, TaskExt, Window, canvas, div, img, point, prelude::FluentBuilder, px,
};

use ain_core::settings::PlayGreeting;

use self::{
    native::{Native, Pointer},
    reveal::AutoHide,
};
use crate::{
    app::Ain,
    config::{HIDDEN_STYLE, Settings},
    draw,
    geometry::{self, DEFAULT_HARDWARE, Hardware, Pill, Size, frame, panel_height, pill_of, size, size_for},
    greeting::{self, Extra},
    motion::{SETTLE, SPRING, Tween},
    notices::Stage,
    ui::{self, color, faded, mix},
    widget::{self, Glance, Mark, Meta, Mounted, Tick, Tone},
};

/// Lucide's "settings" cog (ISC), scaled from its 24 grid.
const GEAR: &str = r#"<g transform="scale(0.6667)" stroke-width="2.25"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></g>"#;
/// A four-pointed star, filled.
const STAR: &str =
    r#"<path transform="scale(1.6)" d="M5 0 6.2 3.8 10 5 6.2 6.2 5 10 3.8 6.2 0 5 3.8 3.8Z" fill="currentColor" stroke="none"/>"#;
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
    /// The Hidden style tucked the pill away, until the cursor rests on its spot.
    hidden: bool,
    /// The tint of whatever is in focus.
    ambient: Option<u32>,
    shape: Tween,
    /// The startup animation playing, and since when: it has the pill until it is over.
    greeting: Option<(&'static str, Instant)>,
    /// The animation the settings last chose: picking another one plays it, as a preview.
    chosen_greeting: String,
    /// The pending open or close, after its hover delay.
    intent: Option<Task<()>>,
    /// The notifications on screen: the pill's own, the bubbles and the unseen dot.
    notices: Entity<Stage>,
    /// The bubbles that take the pointer, in the order the window knows their parts.
    bubbles: Vec<String>,
    /// The bubble under the pointer, where the window watches the pointer itself.
    held: Option<String>,
    _tasks: Vec<Task<()>>,
    _settings: Subscription,
    _notices: Subscription,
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

/// What the corner toasts' window borrows from the island's: taking the pointer only where it draws.
pub use native::Extra as Parts;
#[cfg(windows)]
pub use native::watch_parts;
#[cfg(target_os = "linux")]
pub use native::windowing;
#[cfg(target_os = "linux")]
pub use native::{take_input, top_inset, x11};

impl Island {
    /// Opens the island's window.
    pub fn open(cx: &mut App) {
        let screen = cx.primary_display().map(|display| f32::from(display.bounds().size.width));
        let canvas = bubbles::canvas(CANVAS, screen);
        let options = native::options(cx, canvas);
        cx.open_window(options, move |window, cx| cx.new(|cx| Self::new(canvas, window, cx))).detach_and_log_err(cx);
    }

    fn new(canvas: Size, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let native = Native::attach(window, canvas);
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
        if let Some(pointer) = native.pointer.clone() {
            tasks.push(cx.spawn(async move |this, cx| {
                while let Ok(event) = pointer.recv().await {
                    let heard = this.update(cx, |island, cx| match event {
                        Pointer::Over(over) => island.hover(over, cx),
                        Pointer::Shown(shown) => island.reveal(shown, cx),
                        Pointer::Card(at) => island.over_bubble(at, cx),
                    });
                    if heard.is_err() {
                        return;
                    }
                }
            }));
        }
        let notices = Stage::shared(cx);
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
            hidden: false,
            ambient: None,
            shape: Tween::at_rest(size(0.0, 0.0)),
            greeting: None,
            chosen_greeting: cx.global::<Ain>().settings.general.greeting.clone(),
            intent: None,
            _notices: cx.observe(&notices, |island, _, cx| island.refresh(cx)),
            notices,
            bubbles: Vec::new(),
            held: None,
            _tasks: tasks,
            _settings: cx.observe_global::<Ain>(|island, cx| island.configure(cx)),
        };
        island.configure(cx);
        island.shape = Tween::at_rest(island.target(cx));
        // The startup animation plays first; opening waits for it.
        let chosen = island.chosen_greeting.clone();
        island.play(&chosen);
        // The Play button in Settings.
        widget::follow::<PlayGreeting, _>(cx, |island, PlayGreeting(id), cx| {
            if !island.open {
                island.play(&id);
                cx.notify();
            }
        });
        island
    }

    /// Plays the startup animation `id`, unless it is "none".
    fn play(&mut self, id: &str) {
        self.greeting = greeting::chosen(id).map(|id| (id, Instant::now()));
    }

    /// Follows the settings: sets up newly placed widgets (those already set up keep their state)
    /// and drops the ones no longer placed.
    fn configure(&mut self, cx: &mut Context<Self>) {
        // Picking another startup animation in Settings plays it, as a preview.
        let chosen = cx.global::<Ain>().settings.general.greeting.clone();
        if chosen != self.chosen_greeting {
            if !self.open {
                self.play(&chosen);
            }
            self.chosen_greeting = chosen;
        }
        // A hidden style shows only once the cursor rests at the top center; once shown, it hides
        // again when the island has had time to close after the cursor left.
        let general = &cx.global::<Ain>().settings.general;
        let ms = |ms: u32| Duration::from_millis(u64::from(ms));
        self.native.set_auto_hide(
            (general.style == HIDDEN_STYLE).then(|| AutoHide { dwell: ms(general.reveal_delay), grace: ms(general.close_delay) + FOLD }),
        );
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
        // A notification in the pill widens it too.
        self.wide |= self.notices.read(cx).display().wide();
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
        // Not while a startup animation plays: it has the pill.
        if open == self.open || (open && self.greeting.is_some()) {
            return;
        }
        self.open = open;
        self.notices.update(cx, |stage, cx| stage.set_open(open, cx));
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

    /// The auto-hide rule shows the pill, or tucks it away (folded first).
    fn reveal(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.hidden = !shown;
        if !shown {
            self.set_open(false, cx);
        }
        cx.notify();
    }

    /// The pointer came over a bubble (by its place among the window's parts) or left them: a
    /// bubble's time waits while the pointer is on it.
    fn over_bubble(&mut self, at: Option<usize>, cx: &mut Context<Self>) {
        let now = at.and_then(|at| self.bubbles.get(at).cloned());
        if now == self.held {
            return;
        }
        let before = std::mem::replace(&mut self.held, now.clone());
        self.notices.update(cx, |stage, cx| {
            for (id, held) in before.iter().map(|id| (id, false)).chain(now.iter().map(|id| (id, true))) {
                stage.hold(id, held, cx);
            }
        });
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

/// What a startup animation draws over the pill: a face, stars, or typed text.
fn greeting_extra(extra: &Extra, pill: Size, look: &Look) -> AnyElement {
    let (unit, center, middle) = (look.scale, pill.width / 2.0, pill.height / 2.0);
    let layer = div().absolute().top(px(0.0)).left(px(0.0)).w(px(pill.width)).h(px(pill.height));
    match extra {
        Extra::None => layer.into_any_element(),
        Extra::Face { eyes, cheeks } => {
            let eye = |left: f32| {
                let (wide, tall) = (6.0 * unit * eyes.wide, 8.0 * unit * eyes.tall);
                div()
                    .absolute()
                    .left(px(center + left * unit + eyes.aside + (6.0 * unit - wide) / 2.0))
                    .top(px(middle - tall / 2.0))
                    .w(px(wide))
                    .h(px(tall))
                    .rounded_full()
                    .bg(look.fg)
                    .opacity(eyes.opacity)
            };
            let cheek = |left: f32| {
                div()
                    .absolute()
                    .left(px(center + left * unit))
                    .top(px(middle + 3.0 * unit))
                    .w(px(7.0 * unit))
                    .h(px(4.0 * unit))
                    .rounded_full()
                    .bg(color(0xff7aa8))
                    .opacity(*cheeks)
            };
            layer.child(eye(-11.0)).child(eye(5.0)).child(cheek(-20.0)).child(cheek(13.0)).into_any_element()
        }
        Extra::Stars(stars) => layer
            .children(stars.iter().filter(|star| star.opacity > 0.0 && star.size > 0.5).map(|star| {
                ui::icon(STAR)
                    .absolute()
                    .left(px(star.x * pill.width - star.size / 2.0))
                    .top(px(star.y * pill.height - star.size / 2.0))
                    .size(px(star.size))
                    .text_color(if star.plain { look.fg } else { look.accent })
                    .opacity(star.opacity)
            }))
            .into_any_element(),
        Extra::Typed { text, caret } => layer
            .flex()
            .items_center()
            .justify_center()
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(13.0 * look.text))
            .child(gpui_kit::SharedString::from(text.clone()))
            .child(div().ml(px(2.0)).w(px(2.0 * unit)).h(px(14.0 * look.text)).rounded(px(1.0)).bg(look.accent).opacity(if *caret {
                1.0
            } else {
                0.0
            }))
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
        row.children(glance.art.as_ref().map(|art| img(Arc::clone(&art.0)).size(px(mini)).rounded(px(4.0 * look.scale)).flex_none()))
            .children(glance.mark.map(|kind| mark(kind, look)))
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

/// Both spots, right first: by default the right one holds what changes (music, the timer…).
fn spots<'a>(left: &'a Shown, right: &'a Shown) -> Vec<&'a Glance> {
    [right, left].into_iter().flatten().map(|(_, glance)| glance).collect()
}

/// A glance for styles with room for one: an alert, then a live activity, then the right spot, then the left.
fn lead<'a>(left: &'a Shown, right: &'a Shown) -> Option<&'a Glance> {
    let all = spots(left, right);
    all.iter().find(|glance| glance.tone == Some(Tone::Alert)).or_else(|| all.iter().find(|glance| glance.wide)).or(all.first()).copied()
}

/// A glance using the mic or camera: shown over anything else, as phones do.
fn privacy<'a>(left: &'a Shown, right: &'a Shown) -> Option<&'a Glance> {
    spots(left, right).into_iter().find(|glance| matches!(glance.mark, Some(Mark::Mic | Mark::Camera)))
}

/// Progress (0–1) from the most important glance that has some: a ring, else a level bar.
fn progress_of(left: &Shown, right: &Shown) -> Option<f32> {
    let first = lead(left, right);
    first.into_iter().chain(spots(left, right)).find_map(|glance| glance.progress.or(glance.level)).map(|progress| progress.clamp(0.0, 1.0))
}

/// The one mark a glance comes down to on the Stub, or `None` when it has none (plain text, like
/// the clock): the mic or camera dot, the recording dot, a ring for progress or a level, the music
/// bars. Something asking for attention without a mark shows as a dot.
fn mark_of(glance: &Glance) -> Option<Glance> {
    let bare = Glance { tone: glance.tone, ..Glance::default() };
    if let Some(mark) = glance.mark.filter(|mark| *mark != Mark::Eq) {
        return Some(Glance { mark: Some(mark), ..bare });
    }
    if let Some(progress) = glance.progress.or(glance.level) {
        return Some(Glance { progress: Some(progress), ..bare });
    }
    if glance.mark == Some(Mark::Eq) {
        return Some(Glance { mark: Some(Mark::Eq), ..bare });
    }
    (glance.tone == Some(Tone::Alert)).then_some(Glance { mark: Some(Mark::Rec), ..bare })
}

/// The Sliver: a thin strip without text. A line shows progress in the tint of what is in focus,
/// or stays full while music plays; the strip turns orange when something asks for attention, and
/// dots at its end show the mic or camera in use.
fn sliver(left: &Shown, right: &Shown, alert: bool, height: f32, look: &Look, bg: Hsla) -> impl IntoElement {
    let marks: Vec<Mark> = spots(left, right).into_iter().filter_map(|glance| glance.mark).collect();
    let progress = progress_of(left, right);
    let playing = progress.is_none() && marks.contains(&Mark::Eq);
    let dot = (height * 0.5).max(3.0);
    let (track, fill) = if alert { (bg.opacity(0.25), bg) } else { (look.track, look.accent) };
    div()
        .size_full()
        .flex()
        .items_center()
        .gap(px(4.0 * look.scale))
        .px(px(height * 1.2))
        .when(alert, |strip| strip.bg(look.done))
        .when(progress.is_some() || playing, |strip| {
            strip.child(
                div().flex_1().h(px((height * 0.4).max(2.0))).rounded_full().bg(track).overflow_hidden().child(
                    div().h_full().w(gpui_kit::relative(if playing { 1.0 } else { progress.unwrap_or(0.0) })).rounded_full().bg(fill),
                ),
            )
        })
        .child(
            div()
                .ml_auto()
                .flex()
                .gap(px(3.0 * look.scale))
                .children(marks.contains(&Mark::Camera).then(|| div().size(px(dot)).rounded_full().bg(color(0x30d158))))
                .children(marks.contains(&Mark::Mic).then(|| div().size(px(dot)).rounded_full().bg(look.done))),
        )
}

/// An inverted top corner that melts the pill into the screen's edge: the square beside the pill,
/// minus the quarter disc that rounds it away. `left` is the ear on the pill's left side.
fn ear(size: f32, left: bool, fill: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            // Drawn as the right ear, whose corner at the pill's top is its origin; the left one mirrors it.
            let at = |x: f32, y: f32| {
                let x = if left { size - x } else { x };
                point(bounds.origin.x + px(x), bounds.origin.y + px(y))
            };
            let mut path = PathBuilder::fill();
            path.move_to(at(0.0, 0.0));
            path.line_to(at(size, 0.0));
            const STEPS: usize = 12;
            for step in 0..=STEPS {
                let angle = std::f32::consts::FRAC_PI_2 * step as f32 / STEPS as f32;
                // A quarter circle of radius `size` centered on the ear's far bottom corner.
                path.line_to(at(size - size * angle.sin(), size - size * angle.cos()));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, fill);
            }
        },
    )
    .w(px(size))
    .h(px(size))
    .flex_none()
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
        // A startup animation says how the pill looks while it plays.
        let pose = self.greeting.and_then(|(id, since)| greeting::pose(id, now.duration_since(since), folded, pill.scale));
        if pose.is_some() {
            window.request_animation_frame();
        } else {
            self.greeting = None;
        }
        let shape = pose.as_ref().map_or(shape, |pose| pose.size);
        let glances = pose.as_ref().map_or(1.0, |pose| pose.glances);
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
            .opacity(glances)
            .map(|row| match style {
                "solo" => row.justify_center().child(glance(lead(&self.left, &self.right), &look)),
                // Open, the tabs say it all: the mark and the strip make way.
                "stub" | "sliver" if self.open => row,
                "stub" => {
                    let shown = privacy(&self.left, &self.right).or_else(|| lead(&self.left, &self.right)).and_then(mark_of);
                    row.justify_center().px(px(0.0)).child(glance(shown.as_ref(), &look))
                }
                "sliver" => row.px(px(0.0)).child(sliver(&self.left, &self.right, self.alert, folded.height, &look, color(palette.bg))),
                _ => row
                    .justify_between()
                    .when(bubbles::dotted(&self.notices, cx), |row| row.pl(px(bubbles::dot_room(folded.height, look.scale))))
                    .child(glance(self.left.as_ref().map(|(_, glance)| glance), &look))
                    .child(glance(self.right.as_ref().map(|(_, glance)| glance), &look)),
            });
        // A notification shown in the pill takes the folded row; bubbles sit around the pill as it is now.
        let type_ = bubbles::Type { scale: look.scale, text: look.text, fg: look.fg, muted: look.muted, track: look.track };
        let notice = bubbles::inline(&self.notices, shape.width, row, type_, window, cx).filter(|_| pose.is_none());
        let folded_row = notice.unwrap_or_else(|| folded_row.into_any_element());
        let dot = bubbles::dot(&self.notices, folded.height, type_, window, cx);
        let ear_width = geometry::ear_for(pill.scale);
        let around = bubbles::bubbles(&self.notices, self.native.canvas(), shape, ear_width, self.native.pointer.is_some(), window, cx);
        self.bubbles = around.ids;
        self.native.set_extra(window, around.areas);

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
                    .on_click(|_, _, cx| crate::app::open_settings(cx, None))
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
                    .on_click(|_, _, cx| crate::app::quit(cx))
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

        // The ears grow with the pill size, but never past a thin style's height; a startup
        // animation's drop has none.
        let ears = if pose.is_some() { 0.0 } else { (10.0 * pill.scale).min(shape.height) };
        let extra = pose.as_ref().map(|pose| greeting_extra(&pose.extra, shape, &look));
        div()
            .size_full()
            .relative()
            .flex()
            .justify_center()
            .items_start()
            .font_family(".SystemUIFont")
            .child(ear(ears, true, color(palette.bg)))
            .child(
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
                    .when_some(pose.as_ref(), |island, pose| island.relative().top(px(pose.top)).opacity(pose.opacity).rounded(px(radius)))
                    .children(extra)
                    .children(dot.filter(|_| pose.is_none()))
                    .when(pose.is_none(), |island| island.relative())
                    .when(self.hidden, |island| island.opacity(0.0))
                    .when(self.native.pointer.is_none(), |island| {
                        island.on_hover(cx.listener(|island, over: &bool, _, cx| island.hover(*over, cx)))
                    })
                    .on_click(cx.listener(|island, _, _, cx| island.set_open(true, cx)))
                    .child(folded_row)
                    .when(unfolded > 0.0 || self.open, |island| island.child(panel)),
            )
            .child(ear(ears, false, color(palette.bg)))
            .child(around.layer)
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
    fn the_stub_shows_one_mark_per_glance() {
        let text = Glance::text("12:00");
        assert_eq!(mark_of(&text), None, "plain text has no mark");
        let timer = Glance { progress: Some(0.4), tone: Some(Tone::Muted), ..Glance::text("3:00") };
        assert_eq!(mark_of(&timer), Some(Glance { progress: Some(0.4), tone: Some(Tone::Muted), ..Glance::default() }));
        let music = Glance { mark: Some(Mark::Eq), level: Some(0.5), ..Glance::text("Song") };
        assert_eq!(mark_of(&music).and_then(|mark| mark.progress), Some(0.5), "a level beats the music bars");
        let mic = Glance { mark: Some(Mark::Mic), progress: Some(0.9), ..Glance::text("Zoom") };
        assert_eq!(mark_of(&mic).and_then(|mark| mark.mark), Some(Mark::Mic));
        let alarm = Glance { tone: Some(Tone::Alert), ..Glance::text("Done") };
        assert_eq!(mark_of(&alarm).and_then(|mark| mark.mark), Some(Mark::Rec));
    }

    #[test]
    fn the_mic_and_camera_come_first_and_progress_comes_from_what_leads() {
        let clock = Some(("clock", Glance::text("12:00")));
        let mic = Some(("privacy", Glance { mark: Some(Mark::Mic), ..Glance::text("Zoom") }));
        let timer = Some(("timer", Glance { progress: Some(0.25), ..Glance::text("3:00") }));
        let volume = Some(("volume", Glance { level: Some(1.4), ..Glance::default() }));
        assert_eq!(privacy(&mic, &timer).and_then(|glance| glance.mark), Some(Mark::Mic));
        assert_eq!(privacy(&clock, &timer), None);
        assert_eq!(progress_of(&clock, &timer), Some(0.25));
        assert_eq!(progress_of(&timer, &volume), Some(1.0), "the right spot leads, clamped");
        assert_eq!(progress_of(&clock, &None), None);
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
