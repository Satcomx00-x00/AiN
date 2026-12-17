//! The island: places the widgets per the settings, runs the one-second beat, and folds and
//! unfolds between the pill and its panel.

mod bubbles;
mod native;
pub mod pill;
mod reveal;
pub(crate) mod wings;

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, PathBuilder, Render,
    StatefulInteractiveElement, Styled, Subscription, Task, TaskExt, Window, canvas, div, point, prelude::FluentBuilder, px,
};

use ain_core::{
    notifications::{HistoryChanged, Notification},
    settings::PlayGreeting,
};

use self::{
    native::{Native, Pointer},
    pill::{Look, Spoken},
    reveal::AutoHide,
};
use crate::{
    app::Ain,
    config::{HIDDEN_STYLE, Settings},
    geometry::{self, DEFAULT_HARDWARE, Hardware, Pill, Size, frame, panel_height, pill_of, size, size_for},
    greeting::{self, Extra},
    locale::{Locale, local},
    motion::{FOLD, Glide, UNFOLD, WIDEN},
    notices::Stage,
    screens::{self, Place, Screens},
    ui::{self, color, faded},
    wallpaper,
    widget::{self, Meta, Mounted, Tick, Tone},
};

/// Lucide's "settings" cog (ISC), scaled from its 24 grid.
const GEAR: &str = r#"<g transform="scale(0.6667)" stroke-width="2.25"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></g>"#;
/// A four-pointed star, filled.
const STAR: &str =
    r#"<path transform="scale(1.6)" d="M5 0 6.2 3.8 10 5 6.2 6.2 5 10 3.8 6.2 0 5 3.8 3.8Z" fill="currentColor" stroke="none"/>"#;
const POWER: &str = r#"<path d="M8 2v6"/><path d="M4.6 4.2a5.25 5.25 0 1 0 6.8 0"/>"#;
/// Three dots: the tab that holds the widgets the bar has no room for.
const MORE: &str = r#"<circle cx="3.5" cy="8" r="1.25" fill="currentColor" stroke="none"/><circle cx="8" cy="8" r="1.25" fill="currentColor" stroke="none"/><circle cx="12.5" cy="8" r="1.25" fill="currentColor" stroke="none"/>"#;

/// The most tabs the bar holds, so each stays wide enough to hit; the rest wait behind a last "More" tab.
pub const MAX_TABS: usize = 10;

/// The window: big enough for the widest pill with the tallest panel, so it never resizes.
const CANVAS: Size = size(840.0, 404.0);
/// How long after the island starts to open its wings come out.
const WINGS_AFTER: Duration = Duration::from_millis(140);
/// How long a fold takes to be over: the Hidden style tucks the pill away after it.
const FOLDED_AFTER: Duration = Duration::from_millis(500);
/// Padding around the open panel, and the gap between its rows.
const PAD: f32 = 16.0;
const GAP: f32 = 12.0;
/// What the open panel holds around a tab's content: the tab bar, the gap under it and the padding below.
const CHROME: f32 = 32.0 + GAP + PAD;

struct Slot {
    meta: &'static Meta,
    widget: Box<dyn Mounted>,
    _changed: Subscription,
}

/// The tabs with a place of their own in the bar, and those behind More.
pub fn split<'a>(tabs: &'a [&'static str]) -> (&'a [&'static str], &'a [&'static str]) {
    tabs.split_at(tabs.len().min(MAX_TABS))
}

/// The place in the bar that is highlighted: the shown tab's own, or More's (the one after the
/// last tab) for its list and for a widget picked from it.
pub fn highlighted(tabs: &[&'static str], shown: Option<&str>, listing: bool) -> Option<usize> {
    let at = if listing { MAX_TABS } else { tabs.iter().position(|id| Some(*id) == shown)? };
    Some(at.min(MAX_TABS))
}

/// How long the island waits before it follows the pointer, in ms: it opens after the open delay
/// (at once when it is open already, or still folding back: the panel comes back), and closes
/// after the close delay.
pub fn hover_delay(over: bool, open: bool, folding: bool, open_delay: u32, close_delay: u32) -> u32 {
    match (over, open || folding) {
        (true, true) => 0,
        (true, false) => open_delay,
        (false, _) => close_delay,
    }
}

/// The panel height a tab needs for content measured `content` tall: what its widget asks for,
/// or more when what it shows doesn't fit.
pub fn fitted(asked: Option<f32>, content: Option<f32>) -> Option<f32> {
    match (asked, content.map(|content| (content + CHROME).ceil())) {
        (Some(asked), Some(needed)) => Some(asked.max(needed)),
        (asked, needed) => asked.or(needed),
    }
}

pub struct Island {
    native: Native,
    hardware: Hardware,
    /// Every widget the layout places, set up once.
    mounted: Vec<Slot>,
    open: bool,
    /// The tab shown when open.
    tab: Option<&'static str>,
    /// The More tab shows its list rather than a widget.
    listing: bool,
    /// How tall each tab's content was last measured, when it didn't fit the panel its widget asks for.
    needs: HashMap<&'static str, f32>,
    /// What each end of the pill shows, side by side.
    left: Vec<Spoken>,
    right: Vec<Spoken>,
    /// A glance asks for attention.
    alert: bool,
    /// A glance widens the folded pill into a live activity.
    wide: bool,
    /// The Hidden style tucked the pill away, until the cursor rests on its spot.
    hidden: bool,
    /// The tint of whatever is in focus.
    ambient: Option<u32>,
    shape: Glide,
    /// The startup animation playing, and since when: it has the pill until it is over.
    greeting: Option<(&'static str, Instant)>,
    /// The animation the settings last chose: picking another one plays it, as a preview.
    chosen_greeting: String,
    /// The pending open or close, after its hover delay.
    intent: Option<Task<()>>,
    /// `AIN_TRY_TAB` holds the island open, whatever the pointer does.
    pinned: bool,
    /// The notifications on screen: the pill's own, the bubbles and the unseen dot.
    notices: Entity<Stage>,
    /// The bubbles that take the pointer, in the order the window knows their parts.
    bubbles: Vec<String>,
    /// The bubble under the pointer, where the window watches the pointer itself.
    held: Option<String>,
    /// The notifications the right wing lists, newest first.
    history: Vec<Notification>,
    /// The wings are out: a moment after the island opened, until it folds.
    wings_out: bool,
    /// The pointer is on the pill, and on a wing: the island stays open while it is on either.
    on_pill: bool,
    on_wing: bool,
    /// How the calendar was moved by hand; it starts over each time the island closes.
    browsing: wings::Browsing,
    /// The screen the window is on, and whether it still has to move there.
    place: Option<Place>,
    moving: bool,
    _screens: Subscription,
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
        let screen = screens::display(cx).map(|display| f32::from(display.bounds().size.width));
        let canvas = bubbles::canvas(CANVAS, screen);
        let options = native::options(cx, canvas);
        cx.open_window(options, move |window, cx| cx.new(|cx| Self::new(canvas, window, cx))).detach_and_log_err(cx);
    }

    fn new(canvas: Size, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let place = screens::place(cx);
        let native = Native::attach(window, canvas, place);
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
                        Pointer::Over(over) => island.over_pill(over, cx),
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
            listing: false,
            needs: HashMap::new(),
            left: Vec::new(),
            right: Vec::new(),
            alert: false,
            wide: false,
            hidden: false,
            ambient: None,
            shape: Glide::at_rest(size(0.0, 0.0)),
            greeting: None,
            chosen_greeting: cx.global::<Ain>().settings.general.greeting.clone(),
            intent: None,
            pinned: false,
            _notices: cx.observe(&notices, |island, _, cx| island.refresh(cx)),
            notices,
            bubbles: Vec::new(),
            held: None,
            history: cx.global::<Ain>().services.notifications.list(),
            wings_out: false,
            on_pill: false,
            on_wing: false,
            browsing: wings::Browsing::default(),
            place,
            // GPUI opens an X11 window asked for at the screen's very corner two pixels to its
            // right (its fix for a GNOME bug): as wide as its screen, the island would be off
            // center. The first frame puts it back.
            moving: cfg!(target_os = "linux"),
            _screens: cx.observe_global::<Screens>(|island, cx| island.follow_screen(cx)),
            _tasks: tasks,
            _settings: cx.observe_global::<Ain>(|island, cx| island.configure(cx)),
        };
        island.configure(cx);
        island.shape = Glide::at_rest(island.target(cx));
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
        // The right wing lists what the notification center keeps.
        widget::follow::<HistoryChanged, _>(cx, |island, HistoryChanged(history), cx| {
            island.history = history;
            cx.notify();
        });
        island.try_at_start(cx);
        island
    }

    /// For looking at a tab without the pointer (beside an installed AiN, or from a script): the
    /// tab named by `AIN_TRY_TAB` (a widget's id, or "more" for the More list) opens once the
    /// startup animation is over, and the island stays open whatever the pointer does.
    fn try_at_start(&mut self, cx: &mut Context<Self>) {
        let Some(wanted) = std::env::var("AIN_TRY_TAB").ok().filter(|id| !id.is_empty()) else { return };
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let opened = this.update(cx, |island, cx| {
                    if island.greeting.is_some() {
                        return false;
                    }
                    island.pinned = true;
                    island.set_open(true, cx);
                    match island.tabs(&cx.global::<Ain>().settings).into_iter().find(|id| *id == wanted) {
                        Some(tab) => island.select(tab, cx),
                        None if wanted == "more" => island.list(cx),
                        None => eprintln!("ain: AIN_TRY_TAB names no tab: {wanted}"),
                    }
                    true
                });
                if !matches!(opened, Ok(false)) {
                    return;
                }
            }
        })
        .detach();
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
            (general.style == HIDDEN_STYLE)
                .then(|| AutoHide { dwell: ms(general.reveal_delay), grace: ms(general.close_delay) + FOLDED_AFTER }),
        );
        let placed = cx.global::<Ain>().settings.layout.placed();
        self.mounted.retain(|slot| placed.iter().any(|id| id == slot.meta.id));
        for meta in widget::CATALOGUE {
            if placed.iter().any(|id| id == meta.id) && !self.mounted.iter().any(|slot| slot.meta.id == meta.id) {
                let widget = widget::instance(cx, meta);
                let island = cx.entity().downgrade();
                let changed = widget.on_change(cx, Box::new(move |cx| _ = island.update(cx, |island, cx| island.refresh(cx))));
                self.mounted.push(Slot { meta, widget, _changed: changed });
            }
        }
        let tabs = self.tabs(&cx.global::<Ain>().settings);
        if !self.tab.is_some_and(|tab| tabs.contains(&tab)) {
            self.tab = tabs.first().copied();
        }
        self.listing &= tabs.len() > MAX_TABS;
        self.needs.retain(|id, _| tabs.contains(id));
        self.follow_screen(cx);
        self.refresh(cx);
    }

    /// Another screen was picked, or the screens changed: the window moves when it is drawn next.
    fn follow_screen(&mut self, cx: &mut Context<Self>) {
        let place = screens::place(cx);
        if place != self.place {
            self.place = place;
            self.moving = true;
            cx.notify();
        }
    }

    /// The shown tab's content was measured `content` tall: the panel grows to hold it, and
    /// shrinks back when it no longer needs to.
    fn fit(&mut self, tab: &'static str, content: f32, cx: &mut Context<Self>) {
        if !self.open || self.listing || self.tab != Some(tab) || self.shape.moving(Instant::now()) {
            return;
        }
        let before = self.needs.insert(tab, content);
        if before.is_none_or(|before| (before - content).abs() >= 1.0) {
            self.reshape(cx);
            cx.notify();
        }
    }

    fn slot(&self, id: &str) -> Option<&Slot> {
        self.mounted.iter().find(|slot| slot.meta.id == id)
    }

    /// The tabs to show, in the layout's order.
    fn tabs(&self, settings: &Settings) -> Vec<&'static str> {
        settings.layout.tabs.iter().filter_map(|id| self.slot(id)).filter(|slot| slot.meta.tab).map(|slot| slot.meta.id).collect()
    }

    /// The widgets of a priority list that speak on the pill, dressed as Settings → Pill has them.
    fn pick(&self, spot: &[String], now: u64, cx: &App) -> Vec<Spoken> {
        let speaking = spot.iter().filter_map(|id| self.slot(id)).filter(|slot| slot.meta.glance);
        pill::pick_all(speaking.map(|slot| (slot.meta, slot.widget.glance(now, cx))), &cx.global::<Ain>().settings.pill)
    }

    fn beat(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        for slot in &self.mounted {
            slot.widget.tick(Tick { now, visible: self.open && !self.listing && self.tab == Some(slot.meta.id) }, cx);
        }
        self.refresh(cx);
    }

    /// Reads what the widgets say now, and redraws when the pill would look different: a collapsed
    /// island whose glances are the same as a second ago has nothing new to draw, and drawing it
    /// anyway wakes the GPU every second for the same picture. Open, the panels read the widgets
    /// themselves, so every beat redraws.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        let layout = cx.global::<Ain>().settings.layout.clone();
        let left = self.pick(&layout.glance.left, now, cx);
        let right = self.pick(&layout.glance.right, now, cx);
        let alert = self.mounted.iter().any(|slot| slot.widget.glance(now, cx).is_some_and(|glance| glance.tone == Some(Tone::Alert)));
        let wide = left.iter().chain(&right).any(|(_, glance)| glance.wide)
            // A notification in the pill widens it too.
            || self.notices.read(cx).display().wide();
        // Tint follows what's in focus: the open tab, or whoever speaks on the collapsed pill.
        let focus = if self.open { self.tab } else { right.first().or(left.first()).map(|(id, _)| *id) };
        let ambient = focus.and_then(|id| self.slot(id)).and_then(|slot| slot.widget.ambient(cx));
        let same = (&left, &right, alert, wide, ambient) == (&self.left, &self.right, self.alert, self.wide, self.ambient);
        (self.left, self.right, self.alert, self.wide, self.ambient) = (left, right, alert, wide, ambient);
        self.reshape(cx);
        if !same || self.open {
            cx.notify();
        }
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
            // The More list is as tall as the usual panel; a tab is as tall as its widget asks, or as its content needs.
            let shown = self.tab.filter(|_| !self.listing);
            let asked = shown.and_then(|id| fitted(self.slot(id).and_then(|slot| slot.meta.panel_height), self.needs.get(id).copied()));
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
        let now = Instant::now();
        // Nothing moves when the system asks for less motion.
        if cx.reduce_motion() {
            return self.shape.jump(target, now);
        }
        // Opening and live activities land with a little bounce; folding back just settles. Whatever
        // it was doing, it carries its speed into the new motion.
        let feel = if self.open {
            UNFOLD
        } else if self.wide {
            WIDEN
        } else {
            FOLD
        };
        self.shape.go(target, feel, now);
    }

    fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.intent = None;
        // Not while a startup animation plays: it has the pill.
        if open == self.open || (open && self.greeting.is_some()) || (!open && self.pinned) {
            return;
        }
        self.open = open;
        self.notices.update(cx, |stage, cx| stage.set_open(open, cx));
        // The wings come out once the island has begun to open, and go in with it.
        self.wings_out = false;
        if !open {
            self.browsing = wings::Browsing::default();
        }
        if open {
            cx.spawn(async move |island, cx| {
                cx.background_executor().timer(WINGS_AFTER).await;
                let _ = island.update(cx, |island, cx| {
                    island.wings_out = island.open;
                    cx.notify();
                });
            })
            .detach();
        }
        if open {
            // Opening on an alerting tab: the island opens to that tab's panel.
            let now = now_ms();
            let alerting =
                self.mounted.iter().find(|slot| slot.widget.glance(now, cx).is_some_and(|glance| glance.tone == Some(Tone::Alert)));
            if let Some(slot) = alerting.filter(|slot| slot.meta.tab) {
                self.tab = Some(slot.meta.id);
                self.listing = false;
            }
        }
        self.beat(cx);
    }

    /// The pointer came over the island or left it: open or close after the chosen delay, so
    /// passing the cursor by doesn't pop it and brief exits don't collapse it.
    fn hover(&mut self, over: bool, cx: &mut Context<Self>) {
        let general = &cx.global::<Ain>().settings.general;
        let delay = hover_delay(over, self.open, self.folding(), general.open_delay, general.close_delay);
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

    /// The pointer came over the pill or left it. The island stays open while it is on a wing too:
    /// the two are told apart, and in either order, since the pointer crosses from one to the other.
    fn over_pill(&mut self, over: bool, cx: &mut Context<Self>) {
        self.on_pill = over;
        self.hover(self.on_pill || self.on_wing, cx);
    }

    /// The pointer came over a wing or left it.
    fn over_wing(&mut self, over: bool, cx: &mut Context<Self>) {
        if over != self.on_wing {
            self.on_wing = over;
            self.hover(self.on_pill || self.on_wing, cx);
        }
    }

    /// The pointer came over a bubble (by its place among the window's parts) or left them: a
    /// bubble's time waits while the pointer is on it.
    fn over_bubble(&mut self, at: Option<usize>, cx: &mut Context<Self>) {
        // A part past the bubbles is a wing.
        self.over_wing(at.is_some_and(|at| at >= self.bubbles.len()) && self.open, cx);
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

    /// The calendar moves by `months`.
    fn wing_browse(&mut self, months: i32, cx: &mut Context<Self>) {
        self.browsing.months += months;
        cx.notify();
    }

    /// The calendar goes back to this month.
    fn wing_home(&mut self, cx: &mut Context<Self>) {
        self.browsing.months = 0;
        cx.notify();
    }

    /// A day of the calendar was pressed: picked, or let go when it was the one picked.
    fn wing_pick(&mut self, day: jiff::civil::Date, cx: &mut Context<Self>) {
        self.browsing.picked = if self.browsing.picked == Some(day) { None } else { Some(day) };
        cx.notify();
    }

    /// Whether the island is on its way back to the pill.
    fn folding(&self) -> bool {
        !self.open && self.shape.moving(Instant::now())
    }

    /// The pointer moved over the island: the last word on a leave, where the window's own events
    /// tell where the pointer is. The edge of the window's input, or a hiccup of the desktop, can
    /// report a leave while the pointer is still inside: coming back during the close delay
    /// cancels it, and moving during the fold itself opens again.
    fn stirred(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.intent = None;
        } else if self.folding() && self.greeting.is_none() && !self.hidden {
            self.set_open(true, cx);
        }
    }

    fn select(&mut self, tab: &'static str, cx: &mut Context<Self>) {
        self.tab = Some(tab);
        self.listing = false;
        self.beat(cx);
    }

    /// Shows the More tab's list: the widgets the bar has no room for.
    fn list(&mut self, cx: &mut Context<Self>) {
        self.listing = true;
        self.beat(cx);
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
        self.native.set_hidden(window, self.hidden);
        if self.moving {
            self.moving = !self.native.relocate(window, self.place);
        }

        let curve = settings.general.pill_curve as f32 / 100.0;
        let look = Look::new(palette, self.ambient, pill.scale);
        // How far the island is unfolded, 0–1: the panel fades in with it.
        let rest = folded.height;
        let unfolded = ((shape.height - rest) / (panel_height(None)).max(1.0)).clamp(0.0, 1.0);
        let radius = (shape.height / 2.0 * curve).min(28.0 * curve + (1.0 - unfolded) * shape.height);
        let row = if self.open { folded.height.max(pill.height) } else { folded.height };
        let style = settings.general.style.as_str();

        let said = pill::Folded {
            left: &self.left,
            right: &self.right,
            alert: self.alert,
            open: self.open,
            height: row,
            folded: folded.height,
            dot_room: bubbles::dotted(&self.notices, cx).then(|| bubbles::dot_room(folded.height, look.scale)),
            bg: color(palette.bg),
        };
        // As wide as the island, so each end clips what the pill has no room for.
        let folded_row = pill::row(style, &said, &look).w(px(shape.width)).opacity(glances);
        // A notification shown in the pill takes the folded row; bubbles sit around the pill as it is now.
        let type_ = bubbles::Type { scale: look.scale, text: look.text, fg: look.fg, muted: look.muted, track: look.track };
        let notice = bubbles::inline(&self.notices, shape.width, row, type_, window, cx).filter(|_| pose.is_none());
        let folded_row = notice.unwrap_or_else(|| folded_row.into_any_element());
        let dot = bubbles::dot(&self.notices, folded.height, type_, window, cx);
        let ear_width = geometry::ear_for(pill.scale);
        let around = bubbles::bubbles(&self.notices, self.native.canvas(), shape, ear_width, self.native.watches_hover, window, cx);
        self.bubbles = around.ids;
        // What the wings are drawn from, read now; they are drawn last.
        let wing_options = |key: &str| settings.flag(crate::widgets::wings::META.id, key, true);
        let (wing_calendar, wing_feed) = (wing_options("calendar"), wing_options("feed"));
        let ink = wings::ink(settings.text(crate::widgets::wings::META.id, "text").unwrap_or("auto"), wallpaper::brightness(cx));
        let wings_up = if self.open && self.wings_out && self.greeting.is_none() && !self.hidden { 1.0 } else { 0.0 };
        let center = Arc::clone(&cx.global::<Ain>().services.notifications);

        let tabs = self.tabs(settings);
        let (in_bar, behind) = split(&tabs);
        let lit = highlighted(&tabs, self.tab, self.listing);
        let panel_width = self.target(cx).width.max(geometry::EXPANDED.width);
        let inner = (28.0 * curve - PAD).max(4.0);
        // Icon-only so the tabs fit; each is as wide as the others, and the highlight is the tab's own.
        let tab = |id: &'static str, selected: bool, icon: &'static str| {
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
                .child(ui::icon(icon).text_color(if selected { look.fg } else { look.muted }))
        };
        let own = in_bar.iter().enumerate().filter_map(|(at, &id)| {
            let meta = widget::by_id(id)?;
            Some(tab(id, lit == Some(at), meta.icon).on_click(cx.listener(move |island, _, _, cx| island.select(id, cx))))
        });
        // Past the limit: one more tab, whose panel lists the rest by name. Holding a widget from
        // the list, it wears that widget's icon, so the bar says what is open.
        let held = self.tab.filter(|id| !self.listing && behind.contains(id)).and_then(widget::by_id);
        let more = (!behind.is_empty()).then(|| {
            tab("tab-more", lit == Some(MAX_TABS), held.map_or(MORE, |meta| meta.icon))
                .on_click(cx.listener(|island, _, _, cx| island.list(cx)))
        });
        let head = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().flex_1().min_w_0().flex().p(px(3.0)).rounded(px(inner)).bg(faded(palette.fg, 0.06)).children(own).children(more))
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
        let shown = self.tab.filter(|_| !self.listing);
        let content = shown.and_then(|id| self.slot(id)).map(|slot| slot.widget.view().into_any_element());
        let listed = self.listing.then(|| {
            let item = |meta: &'static Meta| {
                let id = meta.id;
                div()
                    .id(id)
                    .w(px((panel_width - 2.0 * PAD - 6.0) / 2.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .py(px(9.0))
                    .rounded(px(inner))
                    .bg(faded(palette.fg, 0.06))
                    .cursor_pointer()
                    .hover(|item| item.bg(faded(palette.fg, 0.10)))
                    .on_click(cx.listener(move |island, _, _, cx| island.select(id, cx)))
                    .child(ui::icon(meta.icon).text_color(look.muted))
                    .child(div().min_w_0().truncate().child(meta.label))
            };
            div()
                .id("more-list")
                .max_h_full()
                .overflow_y_scroll()
                .flex()
                .flex_wrap()
                .gap(px(6.0))
                .children(behind.iter().filter_map(|id| widget::by_id(id)).map(item))
                .into_any_element()
        });
        // The content's height tells whether the panel holds it: measured as laid out, each time it is drawn.
        let measured = cx.entity().downgrade();
        let fit = move |children: Vec<gpui_kit::Bounds<gpui_kit::Pixels>>, _: &mut Window, cx: &mut App| {
            let (Some(tab), Some(content)) = (shown, children.first().map(|content| f32::from(content.size.height))) else { return };
            let measured = measured.clone();
            cx.defer(move |cx| _ = measured.update(cx, |island, cx| island.fit(tab, content, cx)));
        };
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
                .child(
                    div().flex_1().min_h_0().flex().flex_col().justify_center().on_children_prepainted(fit).children(content.or(listed)),
                ),
        );

        // The ears grow with the pill size, but never past a thin style's height; a startup
        // animation's drop has none, nor has a pill the Hidden style tucked away.
        let ears = if pose.is_some() || self.hidden { 0.0 } else { (10.0 * pill.scale).min(shape.height) };
        // The wings, beside the open island, where its window has room for them.
        let now_local = local(now_ms());
        let out = wings::wings(
            self.native.canvas(),
            panel_width,
            wings_up,
            !self.native.watches_hover,
            &wings::Content {
                now: &now_local,
                locale: Locale::system(),
                history: &self.history,
                center,
                calendar: wing_calendar,
                feed: wing_feed,
                ink,
                browsing: self.browsing,
            },
            cx,
        );
        let mut areas = around.areas;
        areas.extend(out.areas);
        self.native.set_extra(window, areas);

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
                    // Where the cursor itself is watched, what that says is final.
                    .when(!self.native.watches_hover, |island| {
                        island
                            .on_hover(cx.listener(|island, over: &bool, _, cx| island.over_pill(*over, cx)))
                            .on_mouse_move(cx.listener(|island, _, _, cx| island.stirred(cx)))
                    })
                    .on_click(cx.listener(|island, _, _, cx| island.set_open(true, cx)))
                    .child(folded_row)
                    .when(unfolded > 0.0 || self.open, |island| island.child(panel)),
            )
            .child(ear(ears, false, color(palette.bg)))
            .child(around.layer)
            .child(out.layer)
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
    fn opens_after_the_open_delay_and_closes_after_the_close_delay() {
        assert_eq!(hover_delay(true, false, false, 100, 50), 100);
        assert_eq!(hover_delay(false, true, false, 100, 50), 50);
        assert_eq!(hover_delay(false, false, false, 100, 50), 50);
    }

    #[test]
    fn opens_at_once_while_open_or_still_folding() {
        assert_eq!(hover_delay(true, true, false, 100, 50), 0);
        assert_eq!(hover_delay(true, false, true, 100, 50), 0);
    }

    #[test]
    fn the_bar_holds_ten_tabs_and_more_lists_the_rest() {
        const IDS: [&str; 13] = ["t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8", "t9", "t10", "t11", "t12"];
        let (in_bar, behind) = split(&IDS);
        assert_eq!((in_bar.len(), behind), (MAX_TABS, &["t10", "t11", "t12"][..]));
        let (in_bar, behind) = split(&IDS[..3]);
        assert_eq!((in_bar, behind.is_empty()), (&["t0", "t1", "t2"][..], true));
        assert_eq!(split(&IDS[..MAX_TABS]).1.len(), 0, "exactly ten need no More tab");
    }

    #[test]
    fn the_highlight_sits_under_the_shown_tab_or_under_more() {
        const IDS: [&str; 12] = ["t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8", "t9", "t10", "t11"];
        assert_eq!(highlighted(&IDS, Some("t1"), false), Some(1));
        // The More list, and a widget picked from it, are under the More tab.
        assert_eq!(highlighted(&IDS, Some("t11"), false), Some(MAX_TABS));
        assert_eq!(highlighted(&IDS, Some("t0"), true), Some(MAX_TABS));
        assert_eq!(highlighted(&IDS, Some("gone"), false), None);
        assert_eq!(highlighted(&IDS, None, false), None);
    }

    #[test]
    fn the_panel_grows_to_fit_what_its_tab_shows() {
        // What fits leaves the panel as its widget asks, or the usual one.
        assert_eq!(panel_height(fitted(None, None)), 156.0);
        assert_eq!(panel_height(fitted(None, Some(80.0))), 156.0);
        assert_eq!(panel_height(fitted(Some(220.0), Some(100.0))), 220.0);
        // Content that doesn't fit grows it, up to the tallest panel; shorter again, it shrinks back.
        assert_eq!(panel_height(fitted(None, Some(150.2))), 151.0 + CHROME);
        assert_eq!(panel_height(fitted(Some(220.0), Some(200.0))), 200.0 + CHROME);
        assert_eq!(panel_height(fitted(Some(220.0), Some(900.0))), geometry::TALLEST);
    }
}
