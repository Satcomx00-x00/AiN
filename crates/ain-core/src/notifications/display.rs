//! What is on screen: each notification the center says to show, in the format the user picked
//! (in the pill itself, as a bubble under or beside it, or as a toast in a corner of the screen),
//! and for how long. Plain logic, told the time: the app draws what it holds.

use std::collections::VecDeque;

use super::{Animation, NoticeEvent, Notification, NotificationSettings, Side};

/// Most bubbles at once: the island's window has room for three under the pill.
pub const MAX_BUBBLES: usize = 3;

/// A card's time on screen: it runs out unless the pointer is on the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Countdown {
    /// How long it shows before it leaves on its own, in ms; `None` until closed.
    lifetime: Option<u64>,
    left: u64,
    /// Since when it has been running; `None` while it waits.
    started: Option<u64>,
    held: bool,
}

impl Countdown {
    pub fn new(lifetime: Option<u64>, now: u64) -> Self {
        Self { lifetime, left: lifetime.unwrap_or(0), started: lifetime.map(|_| now), held: false }
    }

    /// The pointer came on the card: its time waits.
    pub fn hold(&mut self, now: u64) {
        self.held = true;
        if let Some(started) = self.started.take() {
            self.left = self.left.saturating_sub(now.saturating_sub(started));
        }
    }

    /// The pointer left: its time goes on from where it stopped.
    pub fn release(&mut self, now: u64) {
        self.held = false;
        if self.lifetime.is_some() && self.left > 0 && self.started.is_none() {
            self.started = Some(now);
        }
    }

    /// A newer version shows: its time starts again.
    pub fn restart(&mut self, now: u64) {
        *self = Self { held: self.held, ..Self::new(self.lifetime, now) };
        if self.held {
            self.started = None;
        }
    }

    /// When its time runs out, unless something changes first.
    pub fn deadline(&self) -> Option<u64> {
        Some(self.started? + self.left)
    }

    /// The part of its time that is left, 1–0: what the bar along the bottom shows. `None` for one that stays until closed.
    pub fn left(&self, now: u64) -> Option<f32> {
        let lifetime = self.lifetime.filter(|lifetime| *lifetime > 0)?;
        let left = self.started.map_or(self.left, |started| self.left.saturating_sub(now.saturating_sub(started)));
        Some((left as f32 / lifetime as f32).clamp(0.0, 1.0))
    }
}

/// How a card comes and goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Slide,
    Fade,
    Pop,
    /// Falls from under the pill.
    Drop,
    None,
}

/// Where a sliding card comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Top,
}

/// One notification on screen, as a bubble or a toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub notification: Notification,
    pub countdown: Countdown,
    /// As the settings had them when it came: actions as buttons, larger text, the time left as a bar.
    pub actions: bool,
    pub large_text: bool,
    pub bar: bool,
    pub motion: Motion,
    pub from: Edge,
    /// The animation's length, in ms.
    pub speed: u64,
    /// When it came, and when it started leaving: what its animation is timed from.
    pub entered: u64,
    pub leaving: Option<u64>,
}

impl Card {
    fn new(notification: Notification, settings: &NotificationSettings, motion: Motion, from: Edge, now: u64) -> Self {
        Self {
            notification,
            countdown: Countdown::new(settings.lifetime(), now),
            actions: settings.actions,
            large_text: settings.large_text,
            bar: settings.bar,
            motion,
            from,
            speed: settings.speed.ms(),
            entered: now,
            leaving: None,
        }
    }

    /// How long it takes to leave, in ms: a little quicker than it came.
    pub fn leave_ms(&self) -> u64 {
        if self.motion == Motion::None { 0 } else { self.speed * 4 / 5 }
    }

    fn leave(&mut self, now: u64) {
        if self.leaving.is_none() {
            self.leaving = Some(now);
            self.countdown.hold(now);
        }
    }

    fn gone(&self, now: u64) -> bool {
        self.leaving.is_some_and(|since| now >= since + self.leave_ms())
    }

    fn update(&mut self, notification: &Notification, now: u64) {
        self.notification = notification.clone();
        self.countdown.restart(now);
    }
}

/// The notification the pill itself shows, in place of its glances.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inline {
    pub notification: Notification,
    /// Since when: what its fade-in is timed from.
    pub since: u64,
    until: Option<u64>,
}

/// How bubbles come and go at `side`: a slide drops from under the pill, or comes out of the pill's side.
pub fn bubble_motion(animation: Animation, side: Side) -> (Motion, Edge) {
    let from = match side {
        Side::Left => Edge::Right,
        Side::Right => Edge::Left,
        Side::Center => Edge::Top,
    };
    let motion = match animation {
        Animation::Slide if side == Side::Center => Motion::Drop,
        Animation::Slide => Motion::Slide,
        Animation::Fade => Motion::Fade,
        Animation::Pop => Motion::Pop,
        Animation::None => Motion::None,
    };
    (motion, from)
}

/// How toasts come and go: a slide comes from the screen's edge the corner is on.
pub fn toast_motion(animation: Animation, left: bool) -> (Motion, Edge) {
    let motion = match animation {
        Animation::Slide => Motion::Slide,
        Animation::Fade => Motion::Fade,
        Animation::Pop => Motion::Pop,
        Animation::None => Motion::None,
    };
    (motion, if left { Edge::Left } else { Edge::Right })
}

/// Where a notification shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Pill,
    Bubble,
    Toast,
}

#[derive(Debug, Default)]
pub struct Display {
    settings: NotificationSettings,
    configured: bool,
    /// The island is open: bubbles and the pill's notification step aside.
    open: bool,
    inline: Option<Inline>,
    /// Waiting for the pill, which shows one at a time.
    queue: VecDeque<Notification>,
    /// Oldest first.
    bubbles: Vec<Card>,
    toasts: Vec<Card>,
}

impl Display {
    pub fn settings(&self) -> &NotificationSettings {
        &self.settings
    }

    /// A notifier whose plugin file is off, or any way this build doesn't know, shows as a bubble.
    fn format(&self) -> Format {
        match self.settings.format.as_str() {
            "pill" => Format::Pill,
            "toast" => Format::Toast,
            _ => Format::Bubble,
        }
    }

    /// Follows the settings; another format or place, and what shows now leaves rather than jump.
    pub fn configure(&mut self, next: NotificationSettings, now: u64) {
        let moved = self.configured
            && (self.settings.format != next.format || self.settings.side != next.side || self.settings.corner != next.corner);
        self.settings = next;
        self.configured = true;
        if moved {
            self.bubbles.iter_mut().chain(&mut self.toasts).for_each(|card| card.leave(now));
            self.sweep(now);
        }
    }

    /// The pill moves on to the next notification waiting for it; returns the one whose time is up.
    fn next_inline(&mut self, now: u64) -> Option<String> {
        let over = self.inline.take().map(|inline| inline.notification.id);
        // Kept until the island opens, when it is to stay until seen.
        self.inline = self.queue.pop_front().map(|notification| Inline {
            notification,
            since: now,
            until: self.settings.lifetime().map(|lifetime| now + lifetime),
        });
        over
    }

    fn show_bubble(&mut self, notification: Notification, now: u64) {
        let (motion, from) = bubble_motion(self.settings.animation, self.settings.side);
        self.bubbles.retain(|card| card.notification.id != notification.id);
        self.bubbles.push(Card::new(notification, &self.settings, motion, from, now));
        let room = (self.settings.max as usize).min(MAX_BUBBLES);
        Self::keep_latest(&mut self.bubbles, room, now);
    }

    fn show_toast(&mut self, notification: Notification, now: u64) {
        let (motion, from) = toast_motion(self.settings.animation, self.settings.corner.left());
        self.toasts.retain(|card| card.notification.id != notification.id);
        self.toasts.push(Card::new(notification, &self.settings, motion, from, now));
        Self::keep_latest(&mut self.toasts, self.settings.max as usize, now);
    }

    /// The oldest beyond `room` leave.
    fn keep_latest(cards: &mut [Card], room: usize, now: u64) {
        let staying = cards.iter().filter(|card| card.leaving.is_none()).count();
        cards.iter_mut().filter(|card| card.leaving.is_none()).take(staying.saturating_sub(room)).for_each(|card| card.leave(now));
    }

    /// Takes in what the center says happened. Returns the notifications whose time on screen is
    /// over because of it: the center is to `expire` them.
    pub fn handle(&mut self, event: &NoticeEvent, now: u64) -> Vec<String> {
        let mut over = Vec::new();
        match event {
            NoticeEvent::Show(n) => match self.format() {
                Format::Pill => {
                    self.queue.push_back(n.clone());
                    if self.inline.is_none() {
                        over.extend(self.next_inline(now));
                    }
                }
                Format::Toast => self.show_toast(n.clone(), now),
                Format::Bubble => self.show_bubble(n.clone(), now),
            },
            NoticeEvent::Update(n) => {
                if let Some(inline) = self.inline.as_mut().filter(|inline| inline.notification.id == n.id) {
                    inline.notification = n.clone();
                }
                for card in self.bubbles.iter_mut().chain(&mut self.toasts) {
                    if card.notification.id == n.id && card.leaving.is_none() {
                        card.update(n, now);
                    }
                }
            }
            NoticeEvent::Gone(id) => {
                self.queue.retain(|queued| queued.id != *id);
                if self.inline.as_ref().is_some_and(|inline| inline.notification.id == *id) {
                    over.extend(self.next_inline(now));
                }
                for card in self.bubbles.iter_mut().chain(&mut self.toasts) {
                    if card.notification.id == *id {
                        card.leave(now);
                    }
                }
            }
            NoticeEvent::Action { .. } => {}
        }
        self.sweep(now);
        over
    }

    /// Forgets the cards that are done leaving.
    fn sweep(&mut self, now: u64) {
        self.bubbles.retain(|card| !card.gone(now));
        self.toasts.retain(|card| !card.gone(now));
    }

    /// Time passed. Returns the notifications whose time on screen ran out: the center is to
    /// `expire` them (a transient one is then forgotten).
    pub fn advance(&mut self, now: u64) -> Vec<String> {
        let mut over = Vec::new();
        while self.inline.as_ref().is_some_and(|inline| inline.until.is_some_and(|until| now >= until)) {
            over.extend(self.next_inline(now));
        }
        for card in self.bubbles.iter_mut().chain(&mut self.toasts) {
            if card.leaving.is_none() && card.countdown.deadline().is_some_and(|deadline| now >= deadline) {
                over.push(card.notification.id.clone());
                card.leave(now);
            }
        }
        self.sweep(now);
        over
    }

    /// When `advance` next has something to do, if ever.
    pub fn next_deadline(&self) -> Option<u64> {
        let cards = self.bubbles.iter().chain(&self.toasts).filter_map(|card| match card.leaving {
            Some(since) => Some(since + card.leave_ms()),
            None => card.countdown.deadline(),
        });
        cards.chain(self.inline.as_ref().and_then(|inline| inline.until)).min()
    }

    /// The island opened or folded. Opening it is looking at it: returns the notification the pill
    /// was showing, for the center to `close` as seen.
    pub fn set_open(&mut self, open: bool) -> Option<String> {
        self.open = open;
        self.inline.as_ref().filter(|_| open).map(|inline| inline.notification.id.clone())
    }

    /// The pointer came on a card (`held`) or left it: its time waits meanwhile.
    pub fn hold(&mut self, id: &str, held: bool, now: u64) {
        for card in self.bubbles.iter_mut().chain(&mut self.toasts).filter(|card| card.notification.id == id && card.leaving.is_none()) {
            if held == card.countdown.held {
                continue;
            }
            if held { card.countdown.hold(now) } else { card.countdown.release(now) }
        }
    }

    /// What the pill shows in place of its glances, while folded.
    pub fn inline(&self) -> Option<&Inline> {
        self.inline.as_ref().filter(|_| !self.open)
    }

    /// A notification has the pill: it widens for it, like a live activity.
    pub fn wide(&self) -> bool {
        self.inline.is_some()
    }

    /// The bubbles to draw, newest first (nearest the pill); none while the island is open.
    pub fn bubbles(&self) -> impl Iterator<Item = &Card> {
        self.bubbles.iter().rev().filter(|_| !self.open)
    }

    /// Where bubbles go.
    pub fn side(&self) -> Side {
        self.settings.side
    }

    /// The toasts to draw, from the top of their stack: newest nearest the screen's edge, at the
    /// top in a top corner and at the bottom in a bottom one.
    pub fn toasts(&self) -> Vec<&Card> {
        let mut toasts: Vec<&Card> = self.toasts.iter().collect();
        if self.settings.corner.top() {
            toasts.reverse();
        }
        toasts
    }

    /// Whether anything moves by itself right now: a card coming, going or counting down.
    pub fn busy(&self) -> bool {
        self.inline.is_some() || !self.bubbles.is_empty() || !self.toasts.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notifications::{Center, CenterEvent, Corner, Moment, Notice, Source, Speed};

    /// The center and what shows of it, wired as the app wires them, on a clock the test moves.
    struct Stage {
        center: Center,
        display: Display,
        now: std::sync::Arc<std::sync::atomic::AtomicU64>,
        expired: Vec<String>,
        acted: Vec<(String, String)>,
    }

    impl Stage {
        fn new(change: impl FnOnce(&mut NotificationSettings)) -> Self {
            let now = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(1_000_000));
            let clock = std::sync::Arc::clone(&now);
            let center = Center::new(move || Moment { at: clock.load(std::sync::atomic::Ordering::Relaxed), minute: 12 * 60 });
            let mut stage = Self { center, display: Display::default(), now, expired: Vec::new(), acted: Vec::new() };
            let mut settings = NotificationSettings { animation: Animation::None, seconds: 2, ..NotificationSettings::default() };
            change(&mut settings);
            stage.configure(settings);
            stage
        }

        fn now(&self) -> u64 {
            self.now.load(std::sync::atomic::Ordering::Relaxed)
        }

        fn configure(&mut self, settings: NotificationSettings) {
            self.center.configure(settings.clone());
            self.display.configure(settings, self.now());
        }

        /// Tells the display what the center did.
        fn settle(&mut self) {
            for event in self.center.take_events() {
                let event = match event {
                    CenterEvent::Show(n) => NoticeEvent::Show(n),
                    CenterEvent::Update(n) => NoticeEvent::Update(n),
                    CenterEvent::Gone(id) => NoticeEvent::Gone(id),
                    CenterEvent::Action(n, action) => {
                        self.acted.push((n.id, action));
                        continue;
                    }
                    CenterEvent::Changed => continue,
                };
                let over = self.display.handle(&event, self.now());
                self.expire(over);
            }
        }

        fn expire(&mut self, over: Vec<String>) {
            for id in over {
                self.center.expire(&id);
                self.expired.push(id);
            }
        }

        fn post(&mut self, notice: Notice) -> String {
            let id = self.center.post(&Source::new("mail", "Mail", "<path/>"), notice);
            self.settle();
            id
        }

        /// Lets `ms` pass, a little at a time as the app's timer would.
        fn pass(&mut self, ms: u64) {
            for _ in 0..ms / 50 {
                self.now.fetch_add(50, std::sync::atomic::Ordering::Relaxed);
                let over = self.display.advance(self.now());
                self.expire(over);
            }
        }

        fn open(&mut self, open: bool) {
            if let Some(id) = self.display.set_open(open) {
                self.center.close(&id);
                self.settle();
            }
        }

        fn bubbles(&self) -> Vec<&str> {
            self.display.bubbles().filter(|card| card.leaving.is_none()).map(|card| card.notification.title.as_str()).collect()
        }

        fn toasts(&self) -> Vec<&str> {
            self.display.toasts().into_iter().filter(|card| card.leaving.is_none()).map(|card| card.notification.title.as_str()).collect()
        }

        fn inline(&self) -> Option<&str> {
            self.display.inline().map(|inline| inline.notification.title.as_str())
        }
    }

    #[test]
    fn a_cards_time_waits_while_the_pointer_is_on_it() {
        let mut countdown = Countdown::new(Some(4000), 0);
        assert_eq!((countdown.deadline(), countdown.left(1000)), (Some(4000), Some(0.75)));
        countdown.hold(1000);
        countdown.hold(1000);
        assert_eq!((countdown.deadline(), countdown.left(11_000)), (None, Some(0.75)));
        countdown.release(21_000);
        assert_eq!(countdown.deadline(), Some(24_000), "what was left when the pointer came");
        assert_eq!(countdown.left(24_000), Some(0.0));
    }

    #[test]
    fn a_card_without_a_time_stays_until_closed() {
        let mut sticky = Countdown::new(None, 0);
        sticky.release(10);
        assert_eq!((sticky.deadline(), sticky.left(60_000)), (None, None));
    }

    #[test]
    fn a_newer_version_starts_its_time_again() {
        let mut countdown = Countdown::new(Some(4000), 0);
        countdown.restart(3000);
        assert_eq!(countdown.deadline(), Some(7000));
        // Under the pointer it still waits, with all its time ahead.
        countdown.hold(3500);
        countdown.restart(5000);
        assert_eq!((countdown.deadline(), countdown.left(9000)), (None, Some(1.0)));
        countdown.release(9000);
        assert_eq!(countdown.deadline(), Some(13_000));
    }

    #[test]
    fn the_pill_widens_for_one_at_a_time_each_for_the_chosen_time() {
        let mut stage = Stage::new(|s| s.format = "pill".into());
        let one = stage.post(Notice::new("One").body("first"));
        stage.post(Notice::new("Two"));
        assert_eq!((stage.inline(), stage.display.wide()), (Some("One"), true));
        assert!(stage.bubbles().is_empty() && stage.toasts().is_empty());
        stage.pass(2000);
        assert_eq!(stage.inline(), Some("Two"));
        assert_eq!(stage.expired, [one]);
        stage.pass(2000);
        assert_eq!((stage.inline(), stage.display.wide(), stage.display.busy()), (None, false, false));
    }

    #[test]
    fn the_pill_keeps_one_until_the_island_opens_when_they_stay_until_closed_and_follows_changes() {
        let mut stage = Stage::new(|s| (s.format, s.sticky) = ("pill".into(), true));
        let id = stage.post(Notice::new("Downloading"));
        let queued = stage.post(Notice::new("Queued"));
        stage.center.update(&id, Notice::new("Downloaded"));
        stage.settle();
        stage.pass(60_000);
        assert_eq!(stage.inline(), Some("Downloaded"));
        stage.center.remove(&queued);
        stage.settle();
        stage.open(true);
        assert!(stage.center.list().iter().find(|n| n.id == id).is_some_and(|n| n.seen));
        assert!(!stage.display.wide());
        stage.open(false);
        assert_eq!(stage.inline(), None);
    }

    #[test]
    fn the_pills_notification_steps_aside_while_the_island_is_open() {
        let mut stage = Stage::new(|s| s.format = "pill".into());
        stage.display.set_open(true);
        stage.post(Notice::new("One"));
        assert_eq!(stage.inline(), None);
        stage.display.set_open(false);
        assert_eq!(stage.inline(), Some("One"));
    }

    #[test]
    fn bubbles_leave_once_their_time_is_up() {
        let mut stage = Stage::new(|s| s.max = 5);
        for title in ["1", "2", "3", "4"] {
            stage.post(Notice::new(title));
        }
        assert_eq!(stage.bubbles(), ["4", "3", "2"]);
        stage.pass(2000);
        assert!(stage.bubbles().is_empty() && !stage.display.busy());
        assert_eq!(stage.display.next_deadline(), None);
    }

    #[test]
    fn drops_the_oldest_bubbles_beyond_the_most_the_window_has_room_for() {
        let mut stage = Stage::new(|s| (s.max, s.sticky) = (5, true));
        for title in ["1", "2", "3", "4"] {
            stage.post(Notice::new(title));
        }
        assert_eq!(stage.bubbles(), ["4", "3", "2"]);
        assert_eq!(stage.bubbles().len(), MAX_BUBBLES);
        let mut fewer = Stage::new(|s| (s.max, s.sticky) = (1, true));
        fewer.post(Notice::new("1"));
        fewer.post(Notice::new("2"));
        assert_eq!(fewer.bubbles(), ["2"]);
    }

    #[test]
    fn bubbles_close_act_and_follow_changes_and_step_aside_while_open() {
        let mut stage = Stage::new(|s| (s.sticky, s.side, s.animation) = (true, Side::Left, Animation::Slide));
        let id = stage.post(Notice::new("Mail").action("open", "Open"));
        let card = stage.display.bubbles().next().unwrap();
        assert_eq!((card.motion, card.from, card.speed, card.leave_ms()), (Motion::Slide, Edge::Right, 300, 240));
        stage.center.update(&id, Notice::new("Mail (2)"));
        stage.center.update("nope", Notice::new("x"));
        stage.settle();
        assert_eq!(stage.bubbles(), ["Mail (2)"]);
        stage.open(true);
        assert!(stage.bubbles().is_empty());
        stage.open(false);
        assert_eq!(stage.bubbles(), ["Mail (2)"]);
        stage.center.act(&id, "open");
        stage.settle();
        assert_eq!(stage.acted, [(id, "open".to_string())]);
        // It slides out before it is gone.
        assert!(stage.bubbles().is_empty() && stage.display.busy());
        stage.pass(250);
        assert!(!stage.display.busy());
        let other = stage.post(Notice::new("Other"));
        stage.center.close(&other);
        stage.settle();
        stage.pass(250);
        assert!(stage.bubbles().is_empty() && !stage.display.busy());
    }

    #[test]
    fn a_bubble_drops_from_under_the_pill_and_slides_out_of_its_side() {
        assert_eq!(bubble_motion(Animation::Slide, Side::Center), (Motion::Drop, Edge::Top));
        assert_eq!(bubble_motion(Animation::Slide, Side::Left), (Motion::Slide, Edge::Right));
        assert_eq!(bubble_motion(Animation::Fade, Side::Right), (Motion::Fade, Edge::Left));
        assert_eq!(bubble_motion(Animation::Pop, Side::Center), (Motion::Pop, Edge::Top));
        assert_eq!(toast_motion(Animation::Slide, true), (Motion::Slide, Edge::Left));
        assert_eq!(toast_motion(Animation::None, false), (Motion::None, Edge::Right));
    }

    #[test]
    fn forgets_a_transient_bubble_once_its_time_is_up() {
        let mut stage = Stage::new(|_| {});
        let id = stage.post(Notice::new("Copied").transient(true));
        stage.pass(2000);
        assert_eq!(stage.expired, std::slice::from_ref(&id));
        assert!(stage.bubbles().is_empty());
        stage.center.update(&id, Notice::new("Gone"));
        assert!(stage.center.take_events().is_empty(), "the center forgot it");
    }

    #[test]
    fn a_bubbles_time_waits_under_the_pointer() {
        let mut stage = Stage::new(|_| {});
        let id = stage.post(Notice::new("Hi"));
        stage.pass(1000);
        let now = stage.now();
        stage.display.hold(&id, true, now);
        stage.pass(10_000);
        assert_eq!(stage.bubbles(), ["Hi"]);
        let now = stage.now();
        stage.display.hold(&id, false, now);
        stage.pass(950);
        assert_eq!(stage.bubbles(), ["Hi"]);
        stage.pass(50);
        assert!(stage.bubbles().is_empty());
    }

    #[test]
    fn corner_toasts_are_the_latest_ones_as_many_as_allowed_and_follow_changes() {
        let mut stage = Stage::new(|s| (s.format, s.max) = ("toast".into(), 2));
        let a = stage.post(Notice::new("A"));
        stage.post(Notice::new("B"));
        stage.post(Notice::new("C"));
        // In a top corner the newest is at the top, nearest the screen's edge.
        assert_eq!(stage.toasts(), ["C", "B"]);
        assert!(stage.bubbles().is_empty());
        stage.center.update(&a, Notice::new("A2"));
        let b = stage.center.list()[1].id.clone();
        stage.center.update(&b, Notice::new("B2"));
        stage.settle();
        assert_eq!(stage.toasts(), ["C", "B2"]);
    }

    #[test]
    fn toasts_stack_from_the_screens_edge() {
        let mut stage = Stage::new(|s| (s.format, s.corner, s.sticky) = ("toast".into(), Corner::BottomLeft, true));
        stage.post(Notice::new("a"));
        stage.post(Notice::new("b"));
        assert_eq!(stage.toasts(), ["a", "b"]);
        let card = stage.display.toasts()[0];
        assert_eq!((card.from, card.countdown.left(stage.now())), (Edge::Left, None));
    }

    #[test]
    fn toasts_hear_what_the_user_did_and_say_when_their_time_is_up() {
        let mut stage = Stage::new(|s| s.format = "toast".into());
        let a = stage.post(Notice::new("A").action("go", "Go"));
        let b = stage.post(Notice::new("B"));
        let d = stage.post(Notice::new("D").transient(true));
        stage.center.act(&a, "go");
        stage.center.close(&b);
        stage.settle();
        assert_eq!(stage.acted, [(a, "go".to_string())]);
        assert_eq!(stage.toasts(), ["D"]);
        stage.pass(2000);
        assert_eq!(stage.expired, [d]);
        assert!(stage.toasts().is_empty() && !stage.display.busy());
    }

    #[test]
    fn takes_off_what_shows_when_the_format_or_its_place_changes() {
        let mut stage = Stage::new(|s| s.sticky = true);
        let settings = stage.display.settings().clone();
        stage.post(Notice::new("Bubble"));
        stage.configure(NotificationSettings { side: Side::Right, ..settings.clone() });
        assert!(stage.bubbles().is_empty());
        assert_eq!(stage.display.side(), Side::Right);
        let toast = NotificationSettings { side: Side::Right, format: "toast".into(), ..settings };
        stage.configure(toast.clone());
        stage.post(Notice::new("Toast"));
        stage.configure(NotificationSettings { corner: Corner::BottomLeft, ..toast.clone() });
        assert!(stage.toasts().is_empty());
        // How they move is not where they are: what shows stays.
        stage.post(Notice::new("Stays"));
        stage.configure(NotificationSettings { corner: Corner::BottomLeft, speed: Speed::Slow, ..toast });
        assert_eq!(stage.toasts(), ["Stays"]);
    }

    #[test]
    fn a_way_to_show_this_build_doesnt_know_shows_as_a_bubble() {
        let mut stage = Stage::new(|s| s.format = "ticker".into());
        stage.post(Notice::new("Hello"));
        assert_eq!(stage.bubbles(), ["Hello"]);
    }

    #[test]
    fn says_when_it_next_has_something_to_do() {
        let mut stage = Stage::new(|s| s.animation = Animation::Fade);
        assert_eq!(stage.display.next_deadline(), None);
        let id = stage.post(Notice::new("Hi"));
        let posted = stage.now();
        assert_eq!(stage.display.next_deadline(), Some(posted + 2000));
        stage.center.close(&id);
        stage.settle();
        assert_eq!(stage.display.next_deadline(), Some(posted + 240), "the end of its way out");
    }
}
