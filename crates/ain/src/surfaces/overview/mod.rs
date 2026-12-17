//! The overview: a shortcut puts every widget over the whole screen at once, on the screen under
//! the pointer, the way the Xbox Game Bar does. Panels run down the two sides and show what each
//! widget knows (music and volume, the clipboard, the agent, the timer, the machine, who has the
//! microphone) with the few things to do about it; the middle holds the chat with the agent, and the
//! dialogs a panel asks for come over it. The shortcut again, Esc, a click beside the panels or looking elsewhere
//! takes it away. A new window each time, closed rather than hidden: it holds nothing between.

mod chat;
mod dialogs;
pub(crate) mod model;
mod motion;
mod panels;
mod rails;
mod sessions;
mod slash;

use std::{
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use ain_core::{
    features::{
        clipboard::Clip,
        cockpit::{Phase, View, ViewChanged},
        media::{Control, Track, TrackChanged},
        privacy::UsageChanged,
        transcript::{Line, LinesChanged, Phase as Hearing, PhaseChanged},
        volume::{Output, OutputChanged, Source, SourcesChanged},
    },
    popup::{ActionKind, Surface},
};
use gpui_kit::{
    AnimationExt, AnyWindowHandle, App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, Render, RenderImage, SpringAnimation, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    base::Root,
    component::{ActiveTheme, Theme, ThemeMode},
    div, hsla, px, transparent_black,
};

use self::{
    dialogs::{Done, History, NewTimer},
    model::{Panel, Side},
};
use super::{Surfaces, native, palette};
use crate::{
    app::{self, Ain},
    ui::Look,
    widget::{self},
    widgets::{
        clipboard::Thumbs,
        media::{self, Cover},
        overview::META,
        timer::{self, Clock},
    },
};

/// The command this window answers.
pub const COMMAND: &str = "overview.show";
/// What a column is wide, and how far it keeps from the edge of the screen and from the bar.
const COLUMN: f32 = 312.0;
const MARGIN: f32 = 24.0;
const BAR_TOP: f32 = 20.0;
const BAR_HEIGHT: f32 = 48.0;
const COLUMNS_TOP: f32 = BAR_TOP + BAR_HEIGHT + 20.0;

/// The overview's window, while there is one.
#[derive(Default)]
pub enum State {
    #[default]
    Closed,
    /// Asked for; the system hasn't shown it yet.
    Opening,
    Open {
        window: AnyWindowHandle,
        host: WeakEntity<Host>,
    },
}

/// Shows the overview, or takes it away when it is up: the shortcut works both ways.
pub fn toggle(cx: &mut App) {
    let (window, host) = match &cx.default_global::<Surfaces>().overview {
        State::Opening => return,
        State::Closed => return open(cx),
        State::Open { window, host } => (*window, host.clone()),
    };
    let left = window.update(cx, |_, window, cx| host.update(cx, |host, cx| host.leave(Then::Nothing, window, cx)).is_ok());
    // The window is gone (the system closed it): make another.
    if !left.unwrap_or(false) {
        cx.default_global::<Surfaces>().overview = State::Closed;
        open(cx);
    }
}

fn open(cx: &mut App) {
    cx.default_global::<Surfaces>().overview = State::Opening;
    cx.default_global::<Surfaces>().previous.remember();
    // Still while it is up when the option says so; the system's own wish holds the rest of the time.
    let animate = cx.global::<Ain>().settings.flag(META.id, "animate", true);
    cx.set_reduce_motion(!animate || crate::motion::prefers_reduced_motion());
    // The text fields are the component library's: they read on the dark panels with the dark theme.
    if !cx.theme().mode.is_dark() {
        Theme::change(ThemeMode::Dark, None, cx);
    }
    let display = native::display_under_pointer(cx);
    // On X11 the display is every monitor at once: the overview covers the chosen one only.
    let bounds = display.as_ref().map(|display| crate::screens::area(cx, display.bounds()));
    let options = WindowOptions {
        titlebar: None,
        focus: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        display_id: display.as_ref().map(|display| display.id()),
        window_bounds: bounds.map(WindowBounds::Windowed),
        app_id: Some("dev.satcom.ain".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        native::bare(window);
        // Exactly over the screen, whatever frame the system gives the window.
        if let Some(bounds) = bounds {
            native::cover_screen(window, bounds);
        }
        let host = cx.new(|cx| Host::new(window, cx));
        cx.default_global::<Surfaces>().overview = State::Open { window: window.window_handle(), host: host.downgrade() };
        window.activate_window();
        native::focus(window);
        // The library's root is what its text fields and its Tab key need around them; it must
        // not paint the window, which stays see-through around the panels.
        cx.new(|cx| Root::new(host, window, cx).bg(transparent_black()))
    });
    cx.spawn(async move |cx| {
        if let Err(e) = opened.await {
            eprintln!("ain: couldn't open the overview: {e}");
            cx.update(|cx| cx.default_global::<Surfaces>().overview = State::Closed);
        }
    })
    .detach();
}

/// What to do once the overview is gone: the panels hand over to other windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    Nothing,
    /// The command palette, from the search button.
    Palette,
    /// The agent's own window, to ask it something.
    Ask,
    /// Paste this clip of the history where the user was.
    Paste(u32),
    /// Run this one of the "Do now" panel's commands, with the screen free for it.
    Quick(usize),
}

/// A dialog in the middle of the screen.
enum Dialog {
    History(Entity<History>),
    Timer(Entity<NewTimer>),
    /// The agent's tool call that waits for a yes; what it says is the cockpit's, read as it changes.
    Permission,
}

/// A dialog with a field of its own that a key asks for.
#[derive(Debug, Clone, Copy)]
enum Wanted {
    History,
    Timer,
    /// The chat's field, which would take the key's own character in.
    Chat,
}

/// What the panels show: the widgets' own state, kept up to date while the overview is up.
struct Data {
    /// Unix time in milliseconds, as of the last beat.
    now: u64,
    track: Option<Track>,
    /// The artwork key of the cover shown, or being read.
    art_key: String,
    cover: Option<Cover>,
    /// Covers no longer shown, which the window frees when it next draws.
    retired: Vec<Arc<RenderImage>>,
    output: Option<Output>,
    sources: Vec<Source>,
    clips: Vec<Clip>,
    agent: View,
    /// Whether the transcript listens and what it has heard: all the column needs to know is whether its panel is there.
    hearing: Hearing,
    heard: Vec<Line>,
    /// The updater's state, and whether an install was asked for from here.
    update: ain_core::updater::State,
    installing: bool,
    /// The volume slider being dragged: its source and the level it was last set to.
    held: Option<(Option<String>, f32)>,
}

/// The version of the update put off with "Later", for as long as the app runs.
struct PutOff(String);

impl gpui_kit::Global for PutOff {}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

pub struct Host {
    focus: FocusHandle,
    data: Data,
    clock: Entity<Clock>,
    thumbs: Thumbs,
    /// The focus handles of the controls, by name.
    handles: panels::Handles,
    /// How far the staggered arrival has got: the veil, the bar, then the panels row by row.
    stage: usize,
    /// Asked to go: everything is on its way out.
    closing: bool,
    dialog: Option<Dialog>,
    /// Whether the dialog is on its way in rather than out. It stays while it leaves.
    dialog_open: bool,
    /// Which dialog was last opened or closed, so a timer of an earlier one does nothing.
    dialog_turn: u64,
    dialog_listening: Option<Subscription>,
    /// The panels in the tree: a hidden one stays while it folds away, then goes.
    mounted: [bool; Panel::ALL.len()],
    /// Which panel was last hidden or shown, as `dialog_turn` does for dialogs.
    mount_turn: [u64; Panel::ALL.len()],
    /// The agent's chat, in the middle.
    chat: chat::Chat,
    /// Whether it is on the screen as of the last frame: what the agent's panel needn't offer again.
    chat_visible: bool,
    /// Only a window that had the focus can lose it.
    was_active: bool,
    /// The widgets that draw a panel, once one has: it is drawn again when one of them has something new.
    widgets: Vec<(&'static str, Subscription)>,
    /// When a widget last had the overview drawn again, and whether one is already waiting its turn.
    redrawn: Instant,
    redraw_waits: bool,
}

impl Host {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let services = Arc::clone(&cx.global::<Ain>().services);
        // The mixer is on screen from the first frame: have it read now, not at the first beat.
        services.volume.watch();
        let hidden = hidden_panels(cx);
        let clock = timer::clock(cx);
        cx.observe(&clock, |_, _, cx| cx.notify()).detach();
        // The colors and the options follow the settings, whoever changes them.
        cx.observe_global::<Ain>(|_, cx| cx.notify()).detach();
        // What a widget's panel can't do from where it stands: a dialog, which the overview hosts.
        // Wishes made while no overview was up are not this window's to grant.
        crate::panel::Wishes::take(cx);
        cx.observe_global_in::<crate::panel::Wishes>(window, |host, window, cx| {
            for wish in crate::panel::Wishes::take(cx) {
                if host.dialog.is_some() || host.closing {
                    continue;
                }
                match wish {
                    crate::panel::Wish::Timer => host.open_timer(window, cx),
                    crate::panel::Wish::Ask => host.ask_agent(window, cx),
                    crate::panel::Wish::Review => host.review_request(window, cx),
                }
            }
        })
        .detach();
        let mut host = Self {
            focus: cx.focus_handle(),
            data: Data {
                now: now_ms(),
                track: None,
                art_key: String::new(),
                cover: None,
                retired: Vec::new(),
                output: services.volume.state(),
                sources: services.volume.sources(),
                clips: services.clipboard.items(),
                agent: services.cockpit.state(),
                hearing: services.transcript.state(),
                heard: services.transcript.lines(),
                update: services.updates.report().state,
                installing: false,
                held: None,
            },
            clock,
            thumbs: Thumbs::default(),
            handles: panels::Handles::default(),
            // Nothing arrives one after the other when nothing moves.
            stage: if cx.reduce_motion() { motion::STAGES } else { 0 },
            closing: false,
            dialog: None,
            dialog_open: false,
            dialog_turn: 0,
            dialog_listening: None,
            mounted: Panel::ALL.map(|panel| model::shown(&hidden, panel)),
            mount_turn: [0; Panel::ALL.len()],
            chat: chat::Chat::new(window, cx),
            chat_visible: false,
            was_active: false,
            widgets: Vec::new(),
            redrawn: Instant::now(),
            redraw_waits: false,
        };
        host.thumbs.follow(&host.data.clips);
        host.show_track(services.media.state(), cx);
        widget::follow::<TrackChanged, _>(cx, |host, TrackChanged(track), cx| {
            host.show_track(track, cx);
            cx.notify();
        });
        widget::follow::<OutputChanged, _>(cx, |host, OutputChanged(output), cx| {
            host.data.output = output;
            cx.notify();
        });
        widget::follow::<SourcesChanged, _>(cx, |host, SourcesChanged(sources), cx| {
            host.data.sources = sources;
            cx.notify();
        });
        // The microphone and camera panel is the widget's, which keeps what it reports: the overview only redraws.
        widget::follow::<UsageChanged, _>(cx, |_, _, cx| {
            cx.notify();
        });
        widget::follow::<PhaseChanged, _>(cx, |host, PhaseChanged(phase), cx| {
            // The level moves twenty times a second and isn't drawn: only a change of the panel's being there is worth a frame.
            if model::heard_present(&phase, &host.data.heard) != model::heard_present(&host.data.hearing, &host.data.heard) {
                cx.notify();
            }
            host.data.hearing = phase;
        });
        widget::follow::<LinesChanged, _>(cx, |host, LinesChanged(lines), cx| {
            let was = model::heard_present(&host.data.hearing, &host.data.heard);
            host.data.heard = lines;
            if model::heard_present(&host.data.hearing, &host.data.heard) != was {
                cx.notify();
            }
        });
        widget::follow::<ain_core::updater::UpdateChanged, _>(cx, |host, ain_core::updater::UpdateChanged(report), cx| {
            host.data.update = report.state;
            cx.notify();
        });
        widget::follow::<ViewChanged, _>(cx, |host, ViewChanged(view), cx| {
            host.chat_follow(&view);
            host.data.agent = view;
            host.agent_changed(cx);
            cx.notify();
        });
        // Looking elsewhere takes it away, once it had the focus: a window still on its way up isn't being left.
        cx.observe_window_activation(window, |host, window, cx| {
            if window.is_window_active() {
                host.was_active = true;
            } else if host.was_active {
                host.leave(Then::Nothing, window, cx);
            }
        })
        .detach();
        // Once a second, what the system says without telling: the time, the load, the clipboard.
        cx.spawn(async move |host, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if host.update(cx, |host, cx| host.tick(cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        // The arrival, a step at a time: the veil, the bar, then the panels row by row.
        cx.spawn(async move |host, cx| {
            for stage in 1..=motion::STAGES {
                cx.background_executor().timer(motion::STAGGER).await;
                if host
                    .update(cx, |host, cx| {
                        host.stage = stage;
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
        window.focus(&host.focus, cx);
        host.rescan(true, cx);
        host.reload_sessions(true, cx);
        host
    }

    /// A widget that draws a panel has something new. One that says so twenty times a second (the
    /// transcript's level) gets the overview drawn at most five times, the last word included.
    fn widget_changed(&mut self, cx: &mut Context<Self>) {
        const EVERY: Duration = Duration::from_millis(200);
        let since = self.redrawn.elapsed();
        if since >= EVERY {
            self.redrawn = Instant::now();
            cx.notify();
        } else if !std::mem::replace(&mut self.redraw_waits, true) {
            cx.spawn(async move |host, cx| {
                cx.background_executor().timer(EVERY - since).await;
                let _ = host.update(cx, |host, cx| {
                    host.redraw_waits = false;
                    host.redrawn = Instant::now();
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// The beat: what changes without being told.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let services = Arc::clone(&cx.global::<Ain>().services);
        let now = now_ms();
        self.data.now = now;
        services.volume.watch();
        let clips = services.clipboard.items();
        if clips.iter().map(|clip| clip.id).ne(self.data.clips.iter().map(|clip| clip.id)) {
            self.thumbs.follow(&clips);
            self.data.clips = clips;
        }
        self.clock.update(cx, |clock, cx| clock.settle(now, cx));
        self.chat.tick(now);
        // The harness's files again: a skill installed meanwhile shows with nothing restarted.
        if self.chat_shown(cx) {
            self.rescan(false, cx);
            // The rail beside the chat lists them, and the sheet too.
            self.reload_sessions(false, cx);
        }
        cx.notify();
    }

    /// Takes in the track the player reports, and reads its cover when that changed.
    fn show_track(&mut self, track: Option<Track>, cx: &mut Context<Self>) {
        let key = track.as_ref().map(|track| track.artwork_key.clone()).unwrap_or_default();
        self.data.track = track;
        self.data.now = now_ms();
        if key != self.data.art_key {
            self.read_cover(key, cx);
        }
    }

    /// Reads the cover for `key` off the main thread; the one shown stays until it is ready.
    fn read_cover(&mut self, key: String, cx: &mut Context<Self>) {
        self.data.art_key = key.clone();
        let url = if key.is_empty() { None } else { cx.global::<Ain>().services.media.artwork() };
        let Some(url) = url else { return self.set_cover(None) };
        let decoding = cx.background_executor().spawn(async move { media::decode(&url) });
        cx.spawn(async move |host, cx| {
            let cover = decoding.await;
            // A newer track may have come meanwhile: its cover wins, whichever is read first.
            let _ = host.update(cx, |host, cx| {
                if host.data.art_key == key {
                    host.set_cover(cover);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn set_cover(&mut self, cover: Option<Cover>) {
        if let Some(old) = std::mem::replace(&mut self.data.cover, cover)
            && old.drawn
        {
            self.data.retired.push(old.image);
        }
    }

    /// The agent's state changed: a request answered elsewhere takes its dialog away.
    fn agent_changed(&mut self, cx: &mut Context<Self>) {
        if matches!(self.dialog, Some(Dialog::Permission)) && !matches!(self.data.agent.phase, Phase::Asking { .. }) {
            self.dialog_open = false;
            self.retire_dialog(cx);
        }
    }

    fn act_media(&mut self, control: Control, cx: &mut Context<Self>) {
        // Play and pause show at once, before the player confirms.
        if control == Control::Toggle
            && let Some(track) = &mut self.data.track
        {
            let now = now_ms();
            (track.position_ms, track.measured_at) = (media::position(track, now), now);
            track.playing = !track.playing;
            self.data.now = now;
            cx.notify();
        }
        // A refused control (no player left) changes nothing: there is nothing to say.
        let _ = cx.global::<Ain>().services.media.control(control);
    }

    /// Sets a source's level (the output's when `source` is `None`), and shows it at once so the
    /// slider doesn't jump back before the system reports.
    fn set_level(&mut self, source: Option<String>, level: f32, cx: &mut Context<Self>) {
        if self.data.held.as_ref() == Some(&(source.clone(), level)) {
            return;
        }
        let _ = cx.global::<Ain>().services.volume.set_level(source.clone(), level);
        match &source {
            Some(id) => {
                if let Some(held) = self.data.sources.iter_mut().find(|held| held.id == *id) {
                    held.level = level;
                }
            }
            None => {
                if let Some(output) = &mut self.data.output {
                    output.level = level;
                }
            }
        }
        self.data.held = Some((source, level));
        cx.notify();
    }

    fn release_level(&mut self, cx: &mut Context<Self>) {
        if self.data.held.take().is_some() {
            cx.notify();
        }
    }

    fn set_muted(&mut self, source: Option<String>, muted: bool, cx: &mut Context<Self>) {
        let _ = cx.global::<Ain>().services.volume.set_muted(source.clone(), muted);
        match &source {
            Some(id) => {
                if let Some(held) = self.data.sources.iter_mut().find(|held| held.id == *id) {
                    held.muted = muted;
                }
            }
            None => {
                if let Some(output) = &mut self.data.output {
                    output.muted = muted;
                }
            }
        }
        cx.notify();
    }

    /// Hides or shows a panel, and keeps the choice: the bar's buttons.
    fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        let hidden = model::toggled(&hidden_panels(cx), panel);
        let now_shown = model::shown(&hidden, panel);
        let at = Panel::ALL.iter().position(|other| *other == panel).unwrap_or_default();
        self.mount_turn[at] += 1;
        if now_shown {
            self.mounted[at] = true;
        } else {
            // It folds away first, then leaves the tree, so the keyboard doesn't reach it.
            let turn = self.mount_turn[at];
            cx.spawn(async move |host, cx| {
                cx.background_executor().timer(Duration::from_millis(600)).await;
                let _ = host.update(cx, |host, cx| {
                    if host.mount_turn[at] == turn {
                        host.mounted[at] = false;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        app::save(cx, |settings| settings.set_option(META.id, "hidden", serde_json::json!(hidden)));
        cx.notify();
    }

    /// Takes the overview away, with a last look at the springs going out; then hands over.
    fn leave(&mut self, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.closing, true) {
            return;
        }
        self.dialog_open = false;
        // What the panel showed has been seen.
        cx.global::<Ain>().services.notifications.mark_seen();
        cx.notify();
        // Nothing to wait for when nothing moves on the way out.
        let wait = if cx.reduce_motion() { Duration::ZERO } else { motion::LEAVE_FOR };
        cx.spawn_in(window, async move |host, cx| {
            cx.background_executor().timer(wait).await;
            let _ = host.update_in(cx, |_, window, cx| {
                cx.default_global::<Surfaces>().overview = State::Closed;
                window.remove_window();
                cx.set_reduce_motion(crate::motion::prefers_reduced_motion());
                match then {
                    Then::Nothing => {}
                    Then::Palette => super::show(cx, palette::COMMAND, Surface::Popup),
                    Then::Ask => super::show(cx, super::cockpit::COMMAND, Surface::Popup),
                    Then::Paste(id) => super::paste_clip(cx, id),
                    Then::Quick(at) => run_quick(cx, at),
                }
            });
        })
        .detach();
    }

    /// Puts `dialog` in the middle, in place of any other, and follows how it ends.
    fn open_dialog(&mut self, dialog: Dialog, listening: Option<Subscription>, cx: &mut Context<Self>) {
        self.dialog_turn += 1;
        self.dialog_listening = listening;
        self.dialog = Some(dialog);
        self.dialog_open = true;
        cx.notify();
    }

    /// Downloads the update that is out, installs it and restarts into it.
    fn install_update(&mut self, cx: &mut Context<Self>) {
        self.data.installing = true;
        crate::settings::about::About::install(cx);
        cx.notify();
    }

    /// Puts the update off until a newer version comes: the panel goes, here and in the next overview.
    fn put_off_update(&mut self, cx: &mut Context<Self>) {
        if let ain_core::updater::State::Available { version, .. } = &self.data.update {
            cx.set_global(PutOff(version.clone()));
        }
        // A failed install put off is a failure forgotten.
        self.data.installing = false;
        cx.notify();
    }

    /// The releases page, for an install that didn't go through.
    fn see_releases(&mut self, cx: &mut Context<Self>) {
        let updates = std::sync::Arc::clone(&cx.global::<Ain>().services.updates);
        cx.background_spawn(async move { _ = updates.open_releases() }).detach();
    }

    fn open_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let history = cx.new(|cx| History::new(window, cx));
        let listening = cx.subscribe_in(&history, window, |host, _, done: &Done, window, cx| host.dialog_done(done, window, cx));
        self.open_dialog(Dialog::History(history), Some(listening), cx);
    }

    fn open_timer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let timer = cx.new(|cx| NewTimer::new(window, cx));
        let listening = cx.subscribe_in(&timer, window, |host, _, done: &Done, window, cx| host.dialog_done(done, window, cx));
        self.open_dialog(Dialog::Timer(timer), Some(listening), cx);
    }

    /// The "Ask the agent" button: the chat's field when there is room for the chat, else the agent's own window.
    fn ask_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat_fits(window) {
            self.open_chat(window, cx);
        } else {
            self.leave(Then::Ask, window, cx);
        }
    }

    /// The agent's request, if one waits: in the chat when there is room for it, where the keyboard
    /// starts on the refusal, else as a dialog.
    fn review_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.data.agent.phase, Phase::Asking { .. }) {
            return;
        }
        if !self.chat_fits(window) {
            return self.open_permission(window, cx);
        }
        // Hidden, the chat comes first; its card is there a moment later.
        let was_hidden = !self.chat_shown(cx);
        if was_hidden {
            self.open_chat(window, cx);
        }
        cx.spawn_in(window, async move |host, cx| {
            if was_hidden {
                cx.background_executor().timer(Duration::from_millis(120)).await;
            }
            let _ = host.update_in(cx, |host, window, cx| {
                if let Some(refuse) = host.handles.get("chat-refuse", true, cx) {
                    window.focus(&refuse, cx);
                }
            });
        })
        .detach();
    }

    /// The agent's request, if one waits. Focus goes to its first button, the refusal.
    fn open_permission(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.data.agent.phase, Phase::Asking { .. }) {
            return;
        }
        self.open_dialog(Dialog::Permission, None, cx);
        // The refusal is where the keyboard starts: a yes is never one key away from a surprise.
        if let Some(refuse) = self.handles.get("refuse", true, cx) {
            window.defer(cx, move |window, cx| window.focus(&refuse, cx));
        }
    }

    /// Lets the dialog go, and takes it out of the tree once it has left.
    fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.dialog_open, false) {
            return;
        }
        window.focus(&self.focus, cx);
        self.retire_dialog(cx);
        cx.notify();
    }

    fn retire_dialog(&mut self, cx: &mut Context<Self>) {
        self.dialog_turn += 1;
        let turn = self.dialog_turn;
        cx.spawn(async move |host, cx| {
            cx.background_executor().timer(motion::LEAVE_FOR).await;
            let _ = host.update(cx, |host, cx| {
                if host.dialog_turn == turn && !host.dialog_open {
                    host.dialog = None;
                    host.dialog_listening = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A dialog ended: a clip to paste leaves the overview with it, a timer to start starts here.
    fn dialog_done(&mut self, done: &Done, window: &mut Window, cx: &mut Context<Self>) {
        match done {
            Done::Cancel => self.close_dialog(window, cx),
            Done::Paste(id) => self.leave(Then::Paste(*id), window, cx),
            Done::Start(minutes) => {
                let now = now_ms();
                let duration = minutes * 60_000;
                self.clock.update(cx, |clock, cx| clock.set(timer::toggle(timer::State::Idle { duration }, now), cx));
                self.close_dialog(window, cx);
            }
        }
    }

    /// Opens a dialog a moment after the key that asked for it. The system sends the character a
    /// key types right after the key itself, and a field already in focus would take it in: the
    /// "h" that asked for the history would be the first thing typed in its search.
    fn open_after_key(&mut self, wanted: Wanted, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |host, cx| {
            cx.background_executor().timer(Duration::from_millis(40)).await;
            let _ = host.update_in(cx, |host, window, cx| {
                if host.dialog.is_some() || host.closing {
                    return;
                }
                match wanted {
                    Wanted::History => host.open_history(window, cx),
                    Wanted::Timer => host.open_timer(window, cx),
                    Wanted::Chat => host.open_chat(window, cx),
                }
            });
        })
        .detach();
    }

    /// A key that reaches the window's own focus: Esc, and a letter for each dialog.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let typed = keystroke.key_char.as_deref().unwrap_or("");
        let plain = !keystroke.modifiers.control && !keystroke.modifiers.alt && !keystroke.modifiers.platform;
        if keystroke.key == "escape" {
            cx.stop_propagation();
            // A dropdown of the chat goes first.
            if self.dialog.is_none() && self.chat.sessions.menu().is_some() {
                self.chat.sessions.close_menu();
                cx.notify();
                return;
            }
            match self.dialog {
                None => self.leave(Then::Nothing, window, cx),
                Some(Dialog::Permission) => self.close_dialog(window, cx),
                // These two have their own field to leave from, which hears Esc itself.
                Some(Dialog::History(_) | Dialog::Timer(_)) => {}
            }
            return;
        }
        // Alt and the up and down arrows go from one conversation to the next, wherever the keyboard is.
        if keystroke.modifiers.alt
            && !keystroke.modifiers.control
            && matches!(keystroke.key.as_str(), "up" | "down")
            && self.dialog.is_none()
            && !self.closing
            && self.chat_shown(cx)
            && self.chat_fits(window)
        {
            cx.stop_propagation();
            self.step_conversation(keystroke.key == "up", window, cx);
            return;
        }
        if self.dialog.is_some() || self.closing || !plain || self.chat_focused(window, cx) {
            return;
        }
        match typed {
            "c" | "C" if self.chat_fits(window) => {
                cx.stop_propagation();
                self.open_after_key(Wanted::Chat, window, cx);
            }
            "/" => {
                cx.stop_propagation();
                self.leave(Then::Palette, window, cx);
            }
            "h" | "H" => {
                cx.stop_propagation();
                self.open_after_key(Wanted::History, window, cx);
            }
            "n" | "N" => {
                cx.stop_propagation();
                self.open_after_key(Wanted::Timer, window, cx);
            }
            _ => {}
        }
    }
}

/// Runs the `at`th of the "Do now" commands, as its shortcut would.
fn run_quick(cx: &mut App, at: usize) {
    let Some(id) = model::QUICK.get(at) else { return };
    if let Some(entry) = crate::shortcuts::entries().into_iter().find(|entry| entry.id() == *id) {
        crate::shortcuts::trigger(cx, id, entry.command.surface, ActionKind::Tap);
    }
}

/// The panels the settings say are hidden.
fn hidden_panels(cx: &App) -> Vec<String> {
    let saved = cx.global::<Ain>().settings.option(META.id, "hidden").and_then(serde_json::Value::as_array);
    saved.map(|ids| ids.iter().filter_map(|id| id.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// Whether the panel `id` is on show in the overview (a panel the user hid is not).
pub(crate) fn panel_shown(cx: &App, id: &str) -> bool {
    model::is_shown(&hidden_panels(cx), id)
}

/// Shows or hides the panel `id` and keeps the choice, from Settings: the overview, if it is up,
/// folds the panel away or brings it back on its next frame.
pub(crate) fn set_panel_shown(cx: &mut App, id: &str, shown: bool) {
    let hidden = hidden_panels(cx);
    if model::is_shown(&hidden, id) != shown {
        let hidden = model::toggled_id(&hidden, id);
        app::save(cx, |settings| settings.set_option(META.id, "hidden", serde_json::json!(hidden)));
    }
}

/// What the overview draws, `closing` or not: the target of each of its springs.
impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.data.retired.drain(..) {
            // Nothing to do if the window no longer holds it.
            let _ = window.drop_image(image);
        }
        self.thumbs.tidy(window);
        let look = Look::of(cx);
        let hidden = hidden_panels(cx);
        let (stage, closing) = (self.stage, self.closing);
        // While a dialog is up, or the overview going, the panels are only to look at.
        let live = self.dialog.is_none() && !closing;

        let veil = div()
            .id("veil")
            .absolute()
            .inset_0()
            .bg(hsla(0.62, 0.25, 0.04, 0.68))
            .on_click(cx.listener(|host, _, window, cx| host.leave(Then::Nothing, window, cx)))
            .with_spring(
                "veil",
                SpringAnimation::new(if closing { motion::LEAVE } else { motion::GLIDE }).to(if closing { 0.0 } else { 1.0 }).from(0.0),
                |veil, value| veil.opacity(motion::clamped(value)),
            );

        let bar = self.bar(&look, &hidden, live, motion::Arrival::at(stage, 1, closing), window, cx);
        self.chat_visible = self.chat.mounted_and_shown(cx) && self.chat_fits(window);
        let left = self.column(Side::Left, &hidden, &look, live, stage, closing, window, cx);
        let chat = self.chat(&look, live, motion::Arrival::at(stage, motion::CHAT_TURN, closing), window, cx);
        let right = self.column(Side::Right, &hidden, &look, live, stage, closing, window, cx);
        // In this order Tab goes down the left column, then the chat, then the right column.
        let columns = div().absolute().inset_0().child(left).children(chat).child(right);
        let hint = self.hint(&look, motion::Arrival::at(stage, 1, closing), cx);
        let dialog = self.dialog.take().map(|dialog| {
            let layer = self.dialog_layer(&dialog, &look, cx);
            self.dialog = Some(dialog);
            layer
        });

        div()
            .id("overview")
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(".SystemUIFont")
            .text_size(px(13.0))
            .text_color(look.fg)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(veil)
            // The bar comes first, so that Tab starts there and then goes down the left column, then the right.
            .child(bar)
            .child(columns)
            .child(hint)
            .children(dialog)
    }
}

/// The room the columns leave under them, for what scrolls.
pub fn column_height(window: &Window) -> Pixels {
    (window.viewport_size().height - px(COLUMNS_TOP + MARGIN)).max(px(120.0))
}
