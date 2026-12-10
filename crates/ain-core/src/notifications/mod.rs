//! Notifications: what features post with `notify`, what the island shows (in the pill, as a
//! bubble under or beside it, or as a toast in a corner) and keeps in its history. The user's
//! settings (do not disturb, duration, each source on or off) always apply.
//!
//! No window here: `Center` is the rules and the history, `Display` what is on screen and for how
//! long, and `formats` reads the standard notification formats. The app crate draws them.

mod center;
mod display;
pub mod formats;
mod rules;

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use self::{
    center::{Center, CenterEvent, Hook, HookResult, Hooked, Run, normalize, run_hooks},
    display::{Card, Countdown, Display, Edge, Inline, MAX_BUBBLES, Motion},
    rules::{
        Animation, DEFAULT_FORMAT, Fate, HISTORY, MAX_RANGE, NotificationSettings, Range, SECONDS_RANGE, Side, Speed, fate, in_quiet_hours,
        is_quiet, minutes,
    },
};
pub use crate::toasts::Corner;
use crate::{
    Core, Event,
    common::lock,
    settings::{self, SettingsChanged, TestNotification},
};

/// Most actions a notification keeps.
pub const MAX_ACTIONS: usize = 3;

/// The bell: the history's icon, and the sample notification's.
pub const BELL: &str = r#"<path d="M4.25 11V7.5a3.75 3.75 0 0 1 7.5 0V11l1 1.25h-9.5z"/><path d="M6.75 13.75a1.25 1.25 0 0 0 2.5 0"/>"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Urgency {
    /// Only goes to the history.
    Low,
    #[default]
    Normal,
    /// Shows even in do not disturb, when the user allows it.
    Urgent,
}

impl Urgency {
    fn by_id(id: &str) -> Option<Self> {
        match id {
            "low" => Some(Self::Low),
            "normal" => Some(Self::Normal),
            "urgent" => Some(Self::Urgent),
            _ => None,
        }
    }
}

/// A button on a notification; pressing it sends `NoticeEvent::Action` to whoever posted it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticeAction {
    pub id: String,
    pub label: String,
}

/// What a feature posts; also a change to one already posted, where only what is given changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notice {
    pub title: Option<String>,
    pub body: Option<String>,
    /// Inner SVG markup for a 16×16 stroke icon; the poster's icon when not given.
    pub icon: Option<String>,
    /// At most three; more are dropped.
    pub actions: Option<Vec<NoticeAction>>,
    pub urgency: Option<Urgency>,
    /// A notification with the same tag from the same source replaces the earlier one.
    pub tag: Option<String>,
    /// What it is about, in freedesktop's words: "email.arrived", "transfer.complete", "device.added"…
    pub category: Option<String>,
    /// Shown, never kept: it leaves no trace in the history (nor shows in do not disturb).
    pub transient: Option<bool>,
}

impl Notice {
    pub fn new(title: impl Into<String>) -> Self {
        Self { title: Some(title.into()), ..Self::default() }
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Adds a button.
    pub fn action(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        self.actions.get_or_insert_default().push(NoticeAction { id: id.into(), label: label.into() });
        self
    }

    pub fn urgency(mut self, urgency: Urgency) -> Self {
        self.urgency = Some(urgency);
        self
    }

    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tag = Some(tag.into());
        self
    }

    pub fn category(mut self, category: impl Into<String>) -> Self {
        self.category = Some(category.into());
        self
    }

    pub fn transient(mut self, transient: bool) -> Self {
        self.transient = Some(transient);
        self
    }

    /// A notice as JSON has it, keeping what fits: anything can be posted from outside.
    pub fn from_value(raw: &Value) -> Self {
        let text = |key: &str| raw.get(key).and_then(Value::as_str).map(str::to_owned);
        // A title or a body that isn't text is an empty one, not a missing one.
        let given = |key: &str| raw.get(key).map(|value| value.as_str().unwrap_or_default().to_owned());
        let action = |a: &Value| Some(NoticeAction { id: a.get("id")?.as_str()?.to_owned(), label: a.get("label")?.as_str()?.to_owned() });
        Self {
            title: given("title"),
            body: given("body"),
            icon: text("icon"),
            actions: raw.get("actions").and_then(Value::as_array).map(|list| list.iter().filter_map(action).collect()),
            urgency: raw.get("urgency").and_then(Value::as_str).and_then(Urgency::by_id),
            tag: text("tag"),
            category: text("category"),
            transient: raw.get("transient").and_then(Value::as_bool),
        }
    }
}

/// Who a notification comes from: a widget, or an app on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub label: String,
    /// Inner SVG markup for a 16×16 stroke icon.
    pub icon: String,
}

impl Source {
    pub fn new(id: impl Into<String>, label: impl Into<String>, icon: impl Into<String>) -> Self {
        Self { id: id.into(), label: label.into(), icon: icon.into() }
    }
}

/// A notification as the island keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    pub id: String,
    pub source: Source,
    pub title: String,
    pub body: String,
    pub icon: String,
    pub actions: Vec<NoticeAction>,
    pub urgency: Urgency,
    pub tag: Option<String>,
    pub category: Option<String>,
    pub transient: bool,
    /// When it was posted (or last updated), in ms since the epoch.
    pub at: u64,
    /// False until the user has seen the history or the notification itself.
    pub seen: bool,
}

/// What time it is: in ms since the epoch, and as the minute of the day where the user is (do not
/// disturb follows the clock on the wall).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub at: u64,
    pub minute: u16,
}

impl Moment {
    pub fn now() -> Self {
        let now = jiff::Zoned::now();
        Self {
            at: u64::try_from(now.timestamp().as_millisecond()).unwrap_or(0),
            minute: now.hour().unsigned_abs() as u16 * 60 + now.minute().unsigned_abs() as u16,
        }
    }
}

/// What happens to a notification on screen, in the order it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeEvent {
    /// To show now.
    Show(Notification),
    /// Changed while shown.
    Update(Notification),
    /// To take off the screen, by its id.
    Gone(String),
    /// One of its actions was pressed: for whoever posted it (`notification.source.id`).
    Action { notification: Notification, action: String },
}
impl Event for NoticeEvent {}

/// The history, newest first, after each change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryChanged(pub Vec<Notification>);
impl Event for HistoryChanged {}

/// Who sends the sample notification, and what it says.
fn test_notice() -> (Source, Notice) {
    let notice = Notice::new("This is a test notification")
        .body("Yours show like this: where, for how long and how they move are set in Settings → Notifications.")
        .action("ok", "Got it")
        .tag("test");
    (Source::new("ain", "AiN", BELL), notice)
}

/// The notification center, shared: features post to it, the island shows what it says to and
/// the Notifications tab lists its history.
pub struct Notifications {
    core: Core,
    center: Mutex<Center>,
    /// What happened, not yet told: told in order, whichever thread it happened on.
    outbox: Mutex<VecDeque<CenterEvent>>,
    telling: Mutex<()>,
}

impl Notifications {
    fn new(core: &Core, center: Center) -> Self {
        Self { core: core.clone(), center: Mutex::new(center), outbox: Mutex::default(), telling: Mutex::new(()) }
    }

    fn with<R>(&self, change: impl FnOnce(&mut Center) -> R) -> R {
        let result = {
            let mut center = lock(&self.center);
            let result = change(&mut center);
            lock(&self.outbox).extend(center.take_events());
            result
        };
        self.tell();
        result
    }

    /// Broadcasts what happened. One thread tells at a time: a listener that posts in turn, or
    /// another thread, leaves its events to the one already telling.
    fn tell(&self) {
        loop {
            {
                let Ok(_telling) = self.telling.try_lock() else { return };
                loop {
                    let Some(event) = lock(&self.outbox).pop_front() else { break };
                    match event {
                        CenterEvent::Show(n) => self.core.emit(NoticeEvent::Show(n)),
                        CenterEvent::Update(n) => self.core.emit(NoticeEvent::Update(n)),
                        CenterEvent::Gone(id) => self.core.emit(NoticeEvent::Gone(id)),
                        CenterEvent::Action(notification, action) => self.core.emit(NoticeEvent::Action { notification, action }),
                        CenterEvent::Changed => self.core.emit(HistoryChanged(self.list())),
                    }
                }
            }
            if lock(&self.outbox).is_empty() {
                return;
            }
        }
    }

    /// Posts a notification, shown the way the user chose unless they turned this source off, and
    /// returns its id. One with the same tag from the same source replaces the earlier one.
    pub fn post(&self, source: &Source, notice: Notice) -> String {
        self.with(|center| center.post(source, notice))
    }

    /// Posts a notification and returns it, to change or take back.
    pub fn notify(self: &Arc<Self>, source: &Source, notice: Notice) -> Handle {
        Handle { id: self.post(source, notice), center: Arc::clone(self) }
    }

    pub fn update(&self, id: &str, patch: Notice) {
        self.with(|center| center.update(id, patch));
    }

    /// Takes it back: off the screen and out of the history.
    pub fn remove(&self, id: &str) {
        self.with(|center| center.remove(id));
    }

    /// Closed on screen by the user: it stays in the history, seen.
    pub fn close(&self, id: &str) {
        self.with(|center| center.close(id));
    }

    /// Presses one of its actions.
    pub fn act(&self, id: &str, action: &str) {
        self.with(|center| center.act(id, action));
    }

    /// Its time on screen ran out: a transient one is forgotten.
    pub fn expire(&self, id: &str) {
        self.with(|center| center.expire(id));
    }

    pub fn clear(&self) {
        self.with(Center::clear);
    }

    /// The user has seen them all: the dot on the pill goes.
    pub fn mark_seen(&self) {
        self.with(Center::mark_seen);
    }

    /// The history, newest first.
    pub fn list(&self) -> Vec<Notification> {
        lock(&self.center).list().to_vec()
    }

    pub fn unseen(&self) -> usize {
        lock(&self.center).unseen()
    }

    pub fn configure(&self, settings: NotificationSettings) {
        self.with(|center| center.configure(settings));
    }

    /// The user's rules, as the center applies them now.
    pub fn settings(&self) -> NotificationSettings {
        lock(&self.center).settings().clone()
    }

    /// What may change, quiet or drop notifications before they show, in order.
    pub fn set_hooks(&self, hooks: Vec<Hook>) {
        self.with(|center| center.set_hooks(hooks));
    }
}

/// What `notify` returns: the posted notification, to change or take back.
pub struct Handle {
    pub id: String,
    center: Arc<Notifications>,
}

impl Handle {
    pub fn update(&self, patch: Notice) {
        self.center.update(&self.id, patch);
    }

    pub fn dismiss(&self) {
        self.center.remove(&self.id);
    }
}

/// Posts a notification from a feature that only holds the core; `None` when the center isn't running.
pub fn notify(core: &Core, source: &Source, notice: Notice) -> Option<Handle> {
    Some(core.try_state::<Notifications>()?.notify(source, notice))
}

/// Starts the notification center: it follows the settings, and shows a sample when Settings asks.
pub fn init(core: &Core) -> Arc<Notifications> {
    let read =
        |saved: &Value| NotificationSettings::parse(saved.get("notifications").unwrap_or(&Value::Null), &NotificationSettings::default());
    let mut center = Center::new(Moment::now);
    center.configure(read(&settings::current(core)));
    let notifications = core.manage(Notifications::new(core, center));
    let following = Arc::clone(&notifications);
    core.listen(move |SettingsChanged(saved)| following.configure(read(saved)));
    let testing = Arc::clone(&notifications);
    core.listen(move |_: &TestNotification| {
        let (source, notice) = test_notice();
        testing.post(&source, notice);
    });
    notifications
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Paths;

    fn started() -> (Core, Arc<Notifications>) {
        let core = Core::new(Paths::under(std::path::Path::new("unused")));
        let notifications = init(&core);
        (core, notifications)
    }

    #[test]
    fn features_post_change_and_take_back_through_the_core() {
        let (core, notifications) = started();
        let (events, history) = (core.watch::<NoticeEvent>(), core.watch::<HistoryChanged>());
        let mail = Source::new("mail", "Mail", "<path/>");
        let handle = notify(&core, &mail, Notice::new("Downloading").body("10%")).unwrap();
        handle.update(Notice::default().body("90%"));
        assert_eq!(notifications.list()[0].body, "90%");
        handle.dismiss();
        assert!(notifications.list().is_empty());
        let told: Vec<NoticeEvent> = std::iter::from_fn(|| events.try_recv().ok()).collect();
        assert!(
            matches!(&told[..], [NoticeEvent::Show(_), NoticeEvent::Update(n), NoticeEvent::Gone(id)] if n.body == "90%" && *id == handle.id)
        );
        assert_eq!(std::iter::from_fn(|| history.try_recv().ok()).map(|HistoryChanged(list)| list.len()).collect::<Vec<_>>(), [1, 1, 0]);
        assert!(notify(&Core::new(Paths::under(std::path::Path::new("unused"))), &mail, Notice::new("Nowhere")).is_none());
    }

    #[test]
    fn a_listener_may_post_in_turn_and_hears_everything_in_order() {
        let (core, notifications) = started();
        let again = Arc::clone(&notifications);
        let chat = Source::new("chat", "Chat", "<circle/>");
        core.listen(move |event: &NoticeEvent| {
            if matches!(event, NoticeEvent::Show(n) if n.title == "One") {
                again.post(&chat, Notice::new("Two"));
            }
        });
        let events = core.watch::<NoticeEvent>();
        notifications.post(&Source::new("mail", "Mail", "<path/>"), Notice::new("One"));
        let shown: Vec<String> = std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|event| if let NoticeEvent::Show(n) = event { Some(n.title) } else { None })
            .collect();
        assert_eq!(shown, ["One", "Two"]);
    }

    #[test]
    fn settings_asks_for_a_sample_and_the_action_is_told_to_its_source() {
        let (core, notifications) = started();
        let events = core.watch::<NoticeEvent>();
        settings::test_notification(&core);
        settings::test_notification(&core);
        let list = notifications.list();
        assert_eq!(
            list.iter().map(|n| (n.source.label.as_str(), n.title.as_str())).collect::<Vec<_>>(),
            [("AiN", "This is a test notification")]
        );
        notifications.act(&list[0].id, "ok");
        let acted = std::iter::from_fn(|| events.try_recv().ok()).any(
            |event| matches!(event, NoticeEvent::Action { notification, action } if notification.source.id == "ain" && action == "ok"),
        );
        assert!(acted && notifications.unseen() == 0);
    }

    #[test]
    fn follows_the_saved_settings() {
        let (core, notifications) = started();
        assert_eq!(notifications.settings(), NotificationSettings::default());
        SettingsChanged(json!({ "notifications": { "quiet": true, "muted": ["chat"] } })).emit(&core);
        let events = core.watch::<NoticeEvent>();
        notifications.post(&Source::new("mail", "Mail", "<path/>"), Notice::new("Later"));
        notifications.post(&Source::new("chat", "Chat", "<circle/>"), Notice::new("Never"));
        assert!(events.try_recv().is_err());
        assert_eq!(notifications.list().iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["Later"]);
    }

    #[test]
    fn reads_a_notice_from_json_keeping_what_fits() {
        let read = Notice::from_value(&json!({
            "title": 3, "category": 5, "urgency": "loud", "transient": "yes",
            "actions": [{ "id": "a", "label": "A" }, { "id": 1, "label": "x" }, "nope"],
        }));
        assert_eq!(
            read,
            Notice {
                title: Some(String::new()),
                actions: Some(vec![NoticeAction { id: "a".into(), label: "A".into() }]),
                ..Notice::default()
            }
        );
        assert_eq!(Notice::from_value(&json!({})), Notice::default());
        let full = Notice::from_value(&json!({ "title": "Hi", "body": "There", "urgency": "urgent", "tag": "t", "transient": true }));
        assert_eq!(full, Notice::new("Hi").body("There").urgency(Urgency::Urgent).tag("t").transient(true));
    }
}
