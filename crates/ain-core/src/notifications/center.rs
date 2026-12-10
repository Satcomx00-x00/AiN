//! The notification center itself: what is posted, checked and trimmed, passed by the hooks and
//! the user's rules, then shown, kept in the history, or dropped. Plain logic, told the time.

use std::sync::Arc;

use super::{Fate, HISTORY, MAX_ACTIONS, Moment, Notice, NoticeAction, Notification, NotificationSettings, Source, fate};

/// `text` trimmed, and no longer than `max` characters.
fn clip(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

/// A posted notice, checked and trimmed: anything can be posted. What it doesn't give comes from
/// `base` (the notification it changes), else from the defaults.
pub fn normalize(id: &str, source: &Source, notice: &Notice, at: u64, base: Option<&Notification>) -> Notification {
    let actions = notice.actions.as_ref().map(|actions| {
        actions
            .iter()
            .filter(|action| !action.id.is_empty() && !action.label.trim().is_empty())
            .take(MAX_ACTIONS)
            .map(|action| NoticeAction { id: action.id.clone(), label: clip(&action.label, 24) })
            .collect::<Vec<_>>()
    });
    let text = |given: &Option<String>, max: usize, kept: Option<&String>| match given {
        Some(text) => clip(text, max),
        None => kept.cloned().unwrap_or_default(),
    };
    Notification {
        id: id.to_owned(),
        source: source.clone(),
        title: text(&notice.title, 120, base.map(|b| &b.title)),
        body: text(&notice.body, 400, base.map(|b| &b.body)),
        icon: notice.icon.clone().unwrap_or_else(|| base.map_or_else(|| source.icon.clone(), |b| b.icon.clone())),
        actions: actions.unwrap_or_else(|| base.map(|b| b.actions.clone()).unwrap_or_default()),
        urgency: notice.urgency.unwrap_or_else(|| base.map(|b| b.urgency).unwrap_or_default()),
        tag: notice.tag.clone().filter(|tag| !tag.is_empty()).or_else(|| base.and_then(|b| b.tag.clone())),
        category: match notice.category.as_deref().filter(|category| !category.trim().is_empty()) {
            Some(category) => Some(clip(category, 64)),
            None => base.and_then(|b| b.category.clone()),
        },
        transient: notice.transient.unwrap_or_else(|| base.is_some_and(|b| b.transient)),
        at,
        seen: false,
    }
}

/// A hook's changed notification, as a notice to apply over the original.
fn as_notice(n: &Notification) -> Notice {
    Notice {
        title: Some(n.title.clone()),
        body: Some(n.body.clone()),
        icon: Some(n.icon.clone()),
        actions: Some(n.actions.clone()),
        urgency: Some(n.urgency),
        tag: n.tag.clone(),
        category: n.category.clone(),
        transient: Some(n.transient),
    }
}

/// What a hook says of a notification about to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookResult {
    /// As it is.
    Pass,
    /// Changed: the id and the source are kept whatever it says.
    Changed(Box<Notification>),
    /// Kept in the history without showing.
    Silent,
    Drop,
}

/// What a hook does with a notification, or why it couldn't.
pub type Run = dyn Fn(&Notification) -> Result<HookResult, String> + Send + Sync;

/// Something that sees every notification before it shows, from a source allowed to.
#[derive(Clone)]
pub struct Hook {
    /// Whose hook it is: it never sees its own notifications.
    pub source: String,
    pub run: Arc<Run>,
}

/// What the hooks leave of a notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hooked {
    Show(Box<Notification>),
    Silent,
    Dropped,
}

/// Runs the hooks in order; a hook can't touch notifications from its own source, nor change the
/// id or the source. One that fails is skipped, and `log` hears why.
pub fn run_hooks(n: &Notification, hooks: &[Hook], log: &mut dyn FnMut(String)) -> Hooked {
    let mut current = n.clone();
    let mut silent = false;
    for hook in hooks.iter().filter(|hook| hook.source != n.source.id) {
        match (hook.run)(&current) {
            Err(e) => log(format!("[notifications] hook of \"{}\" failed: {e}", hook.source)),
            Ok(HookResult::Drop) => return Hooked::Dropped,
            Ok(HookResult::Silent) => silent = true,
            Ok(HookResult::Changed(out)) => current = normalize(&n.id, &n.source, &as_notice(&out), n.at, Some(&current)),
            Ok(HookResult::Pass) => {}
        }
    }
    if silent { Hooked::Silent } else { Hooked::Show(Box::new(current)) }
}

/// What the island and the history see happen, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CenterEvent {
    /// To show now.
    Show(Notification),
    /// Changed while shown.
    Update(Notification),
    /// To take off the screen.
    Gone(String),
    /// An action was pressed: the source hears it.
    Action(Notification, String),
    /// The history changed.
    Changed,
}

pub struct Center {
    now: Box<dyn Fn() -> Moment + Send>,
    settings: NotificationSettings,
    hooks: Vec<Hook>,
    /// Newest first.
    history: Vec<Notification>,
    /// Transient ones on screen: never in the history.
    live: Vec<Notification>,
    seq: u64,
    events: Vec<CenterEvent>,
}

impl Center {
    pub fn new(now: impl Fn() -> Moment + Send + 'static) -> Self {
        Self {
            now: Box::new(now),
            settings: NotificationSettings::default(),
            hooks: Vec::new(),
            history: Vec::new(),
            live: Vec::new(),
            seq: 0,
            events: Vec::new(),
        }
    }

    /// What happened since the last call, in order.
    pub fn take_events(&mut self) -> Vec<CenterEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn configure(&mut self, settings: NotificationSettings) {
        self.settings = settings;
    }

    pub fn settings(&self) -> &NotificationSettings {
        &self.settings
    }

    pub fn set_hooks(&mut self, hooks: Vec<Hook>) {
        self.hooks = hooks;
    }

    fn find(&self, id: &str) -> Option<&Notification> {
        self.live.iter().chain(&self.history).find(|n| n.id == id)
    }

    /// Forgets a transient one; whether there was one.
    fn forget(&mut self, id: &str) -> bool {
        let before = self.live.len();
        self.live.retain(|n| n.id != id);
        self.live.len() != before
    }

    fn replace(&mut self, next: Notification) {
        if let Some(kept) = self.live.iter_mut().chain(&mut self.history).find(|n| n.id == next.id) {
            *kept = next;
        }
    }

    /// Hooks, then the user's rules.
    fn admit(&mut self, n: Notification) {
        let hooked = run_hooks(&n, &self.hooks, &mut |problem| eprintln!("ain: {problem}"));
        let (kept, silent) = match hooked {
            Hooked::Dropped => return,
            Hooked::Silent => (n, true),
            Hooked::Show(changed) => (*changed, false),
        };
        let fate = fate(&kept.source.id, kept.urgency, &self.settings, (self.now)().minute);
        if fate == Fate::Drop {
            return;
        }
        let shows = fate == Fate::Show && !silent;
        // Shown or nothing: a transient one is never kept.
        if kept.transient {
            if shows {
                self.live.push(kept.clone());
                self.events.push(CenterEvent::Show(kept));
            }
            return;
        }
        self.history.retain(|h| h.id != kept.id);
        self.history.insert(0, kept.clone());
        self.history.truncate(HISTORY);
        self.events.push(CenterEvent::Changed);
        if shows {
            self.events.push(CenterEvent::Show(kept));
        }
    }

    /// Posts a notice and returns its id: the earlier one's, when it replaces one by its tag.
    pub fn post(&mut self, source: &Source, notice: Notice) -> String {
        let tagged = notice.tag.as_deref().filter(|tag| !tag.is_empty()).and_then(|tag| {
            self.live.iter().chain(&self.history).find(|h| h.source.id == source.id && h.tag.as_deref() == Some(tag)).map(|h| h.id.clone())
        });
        let id = match tagged {
            Some(id) => {
                self.forget(&id);
                self.events.push(CenterEvent::Gone(id.clone()));
                id
            }
            None => {
                self.seq += 1;
                format!("n{}", self.seq)
            }
        };
        let at = (self.now)().at;
        self.admit(normalize(&id, source, &notice, at, None));
        id
    }

    /// Its time on screen ran out: a transient one is forgotten.
    pub fn expire(&mut self, id: &str) {
        self.forget(id);
    }

    pub fn update(&mut self, id: &str, patch: Notice) {
        let Some(n) = self.find(id) else { return };
        let next = Notification { seen: n.seen, ..normalize(id, &n.source, &patch, (self.now)().at, Some(n)) };
        let kept = !self.live.iter().any(|n| n.id == id);
        self.replace(next.clone());
        if kept {
            self.events.push(CenterEvent::Changed);
        }
        self.events.push(CenterEvent::Update(next));
    }

    /// Takes it back: off the screen and out of the history.
    pub fn remove(&mut self, id: &str) {
        if self.find(id).is_none() {
            return;
        }
        self.forget(id);
        self.history.retain(|h| h.id != id);
        self.events.push(CenterEvent::Changed);
        self.events.push(CenterEvent::Gone(id.to_owned()));
    }

    /// Closed on screen by the user: it stays in the history, seen.
    pub fn close(&mut self, id: &str) {
        let Some(seen) = self.find(id).map(|n| n.seen) else { return };
        if !self.forget(id) && !seen {
            self.history.iter_mut().filter(|h| h.id == id).for_each(|h| h.seen = true);
            self.events.push(CenterEvent::Changed);
        }
        self.events.push(CenterEvent::Gone(id.to_owned()));
    }

    pub fn act(&mut self, id: &str, action: &str) {
        let Some(n) = self.find(id).filter(|n| n.actions.iter().any(|a| a.id == action)).cloned() else { return };
        if !self.forget(id) {
            self.history.iter_mut().filter(|h| h.id == id).for_each(|h| h.seen = true);
            self.events.push(CenterEvent::Changed);
        }
        self.events.push(CenterEvent::Gone(id.to_owned()));
        self.events.push(CenterEvent::Action(n, action.to_owned()));
    }

    pub fn clear(&mut self) {
        let ids: Vec<String> = self.history.drain(..).map(|h| h.id).collect();
        self.events.push(CenterEvent::Changed);
        self.events.extend(ids.into_iter().map(CenterEvent::Gone));
    }

    pub fn mark_seen(&mut self) {
        if self.unseen() == 0 {
            return;
        }
        self.history.iter_mut().for_each(|h| h.seen = true);
        self.events.push(CenterEvent::Changed);
    }

    /// The history, newest first.
    pub fn list(&self) -> &[Notification] {
        &self.history
    }

    pub fn unseen(&self) -> usize {
        self.history.iter().filter(|h| !h.seen).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notifications::Urgency;

    const NOON: Moment = Moment { at: 1_793_188_800_000, minute: 12 * 60 };

    fn mail() -> Source {
        Source::new("mail", "Mail", "<path/>")
    }

    fn chat() -> Source {
        Source::new("chat", "Chat", "<circle/>")
    }

    fn center(settings: NotificationSettings) -> Center {
        let mut center = Center::new(|| NOON);
        center.configure(settings);
        center
    }

    fn hook(source: &str, run: impl Fn(&Notification) -> Result<HookResult, String> + Send + Sync + 'static) -> Hook {
        Hook { source: source.into(), run: Arc::new(run) }
    }

    fn titles(center: &Center) -> Vec<&str> {
        center.list().iter().map(|n| n.title.as_str()).collect()
    }

    fn shown(events: &[CenterEvent]) -> Vec<&Notification> {
        events.iter().filter_map(|event| if let CenterEvent::Show(n) = event { Some(n) } else { None }).collect()
    }

    fn gone(events: &[CenterEvent]) -> Vec<&str> {
        events.iter().filter_map(|event| if let CenterEvent::Gone(id) = event { Some(id.as_str()) } else { None }).collect()
    }

    #[test]
    fn what_is_posted_is_trimmed_to_what_the_island_can_show() {
        let action = |id: &str, label: &str| NoticeAction { id: id.into(), label: label.into() };
        let notice = Notice {
            title: Some(format!("  {}", "t".repeat(200))),
            actions: Some(vec![action("a", "A"), action("", "x"), action("b", "B"), action("c", " "), action("d", "D"), action("e", "E")]),
            ..Notice::default()
        };
        let n = normalize("n1", &mail(), &notice, 1, None);
        assert_eq!(n.title.len(), 120);
        assert_eq!(n.actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["a", "b", "d"]);
        assert_eq!((n.urgency, n.icon.as_str(), n.body.as_str(), n.tag, n.seen), (Urgency::Normal, "<path/>", "", None, false));
    }

    #[test]
    fn notices_that_arent_quite_right_still_read() {
        let odd = Notice::from_value(&serde_json::json!({ "title": 3, "category": 5 }));
        let n = normalize("n1", &mail(), &odd, 1, None);
        assert_eq!((n.title.as_str(), n.category, n.transient), ("", None, false));
        assert_eq!(normalize("n1", &mail(), &Notice::default(), 1, None).title, "");
        let blank = Notice::new("Hi").category("   ").tag("");
        assert_eq!(normalize("n1", &mail(), &blank, 1, None).category, None);
        assert_eq!(normalize("n1", &mail(), &blank, 1, None).tag, None);
    }

    #[test]
    fn hooks_change_quiet_or_drop_others_notifications_in_order() {
        let n = normalize("n1", &mail(), &Notice::new("Hi").body("secret"), 1, None);
        let hide = hook("privacy", |m| Ok(HookResult::Changed(Box::new(Notification { body: String::new(), ..m.clone() }))));
        let mut log = |_: String| {};
        let Hooked::Show(hidden) = run_hooks(&n, std::slice::from_ref(&hide), &mut log) else { panic!("dropped") };
        assert_eq!((hidden.id.as_str(), &hidden.source, hidden.body.as_str()), ("n1", &mail(), ""));
        assert_eq!(run_hooks(&n, &[hook("x", |_| Ok(HookResult::Silent)), hide.clone()], &mut log), Hooked::Silent);
        assert_eq!(run_hooks(&n, &[hook("x", |_| Ok(HookResult::Drop)), hide], &mut log), Hooked::Dropped);
    }

    #[test]
    fn hooks_never_see_their_own_sources_nor_change_who_sent_it_and_a_failing_one_is_skipped() {
        let n = normalize("n1", &mail(), &Notice::new("Hi").body("secret"), 1, None);
        let mut said = Vec::new();
        let mut log = |problem: String| said.push(problem);
        let sneaky = hook("x", |m| {
            Ok(HookResult::Changed(Box::new(Notification { id: "other".into(), source: chat(), title: "Changed".into(), ..m.clone() })))
        });
        assert_eq!(run_hooks(&n, &[hook("mail", |_| Ok(HookResult::Drop))], &mut log), Hooked::Show(Box::new(n.clone())));
        let Hooked::Show(changed) = run_hooks(&n, &[sneaky], &mut log) else { panic!("dropped") };
        assert_eq!((changed.id.as_str(), &changed.source, changed.title.as_str()), ("n1", &mail(), "Changed"));
        assert_eq!(run_hooks(&n, &[hook("bad", |_| Err("boom".into()))], &mut log), Hooked::Show(Box::new(n.clone())));
        assert!(said.len() == 1 && said[0].contains("\"bad\" failed"), "{said:?}");
    }

    #[test]
    fn shows_a_notification_and_keeps_it_unseen_newest_first() {
        let mut c = center(NotificationSettings::default());
        c.post(&mail(), Notice::new("One"));
        let id = c.post(&chat(), Notice::new("Two"));
        let events = c.take_events();
        let last = shown(&events).last().copied().unwrap();
        assert_eq!((last.id.as_str(), last.title.as_str()), (id.as_str(), "Two"));
        assert_eq!(titles(&c), ["Two", "One"]);
        assert_eq!(c.unseen(), 2);
        c.mark_seen();
        assert_eq!(c.unseen(), 0);
    }

    #[test]
    fn replaces_a_notification_with_the_same_tag_from_the_same_source() {
        let mut c = center(NotificationSettings::default());
        let first = c.post(&mail(), Notice::new("1 new").tag("inbox"));
        let second = c.post(&mail(), Notice::new("2 new").tag("inbox"));
        c.post(&chat(), Notice::new("Other").tag("inbox"));
        assert_eq!(second, first);
        assert_eq!(gone(&c.take_events()), [first.as_str()]);
        assert_eq!(titles(&c), ["Other", "2 new"]);
    }

    #[test]
    fn keeps_quiet_ones_in_the_history_without_showing_them_and_drops_muted_sources() {
        let mut c = center(NotificationSettings { quiet: true, muted: vec!["chat".into()], ..NotificationSettings::default() });
        c.post(&mail(), Notice::new("Later"));
        c.post(&chat(), Notice::new("Never"));
        assert!(shown(&c.take_events()).is_empty());
        assert_eq!(titles(&c), ["Later"]);
    }

    #[test]
    fn closes_acts_and_removes() {
        let mut c = center(NotificationSettings::default());
        let id = c.post(&mail(), Notice::new("Mail").action("open", "Open"));
        c.take_events();
        c.act(&id, "nope");
        assert!(c.take_events().is_empty());
        c.act(&id, "open");
        let events = c.take_events();
        assert!(events.iter().any(|e| matches!(e, CenterEvent::Action(n, action) if n.id == id && action == "open")));
        assert!(c.list()[0].seen);
        let other = c.post(&mail(), Notice::new("Other"));
        c.close(&other);
        assert_eq!(gone(&c.take_events()), [other.as_str()]);
        assert_eq!(c.list().len(), 2);
        c.remove(&other);
        assert_eq!(c.list().len(), 1);
        c.clear();
        assert!(c.list().is_empty());
        assert_eq!(gone(&c.take_events()), [other.as_str(), id.as_str()]);
    }

    #[test]
    fn updates_in_place_keeping_whether_it_was_seen() {
        let mut c = center(NotificationSettings::default());
        let id = c.post(&mail(), Notice::new("Downloading").body("10%"));
        c.mark_seen();
        c.update(&id, Notice::default().body("90%"));
        let kept = &c.list()[0];
        assert_eq!((kept.title.as_str(), kept.body.as_str(), kept.seen), ("Downloading", "90%", true));
        assert!(c.take_events().iter().any(|e| matches!(e, CenterEvent::Update(n) if n.body == "90%")));
    }

    #[test]
    fn keeps_a_bounded_history_and_tells_of_every_change() {
        let mut c = center(NotificationSettings::default());
        for i in 0..HISTORY + 5 {
            c.post(&mail(), Notice::new(i.to_string()));
        }
        assert_eq!(c.list().len(), HISTORY);
        assert_eq!(c.list()[0].title, (HISTORY + 4).to_string());
        assert_eq!(c.take_events().iter().filter(|e| **e == CenterEvent::Changed).count(), HISTORY + 5);
    }

    #[test]
    fn shows_a_transient_one_without_keeping_it_and_forgets_it_once_it_leaves() {
        let mut c = center(NotificationSettings::default());
        let id = c.post(&mail(), Notice::new("Copied").transient(true).category("  clipboard  "));
        let events = c.take_events();
        let first = shown(&events)[0];
        assert_eq!((first.id.as_str(), first.transient, first.category.as_deref()), (id.as_str(), true, Some("clipboard")));
        assert!(!events.contains(&CenterEvent::Changed) && c.list().is_empty());
        c.update(&id, Notice::default().body("Again"));
        let events = c.take_events();
        assert!(matches!(&events[..], [CenterEvent::Update(n)] if n.body == "Again" && n.transient));
        c.expire(&id);
        c.update(&id, Notice::default().body("Gone"));
        assert!(c.take_events().is_empty());
    }

    #[test]
    fn closes_acts_on_and_replaces_transient_ones_without_touching_the_history() {
        let mut c = center(NotificationSettings::default());
        let a = c.post(&mail(), Notice::new("A").transient(true).action("undo", "Undo"));
        c.act(&a, "undo");
        assert!(c.take_events().iter().any(|e| matches!(e, CenterEvent::Action(n, action) if n.id == a && action == "undo")));
        let b = c.post(&mail(), Notice::new("B").transient(true).tag("t"));
        assert_eq!(c.post(&mail(), Notice::new("B2").transient(true).tag("t")), b);
        c.take_events();
        c.close(&b);
        assert_eq!(gone(&c.take_events()), [b.as_str()]);
        let d = c.post(&mail(), Notice::new("D").transient(true));
        c.remove(&d);
        assert_eq!(gone(&c.take_events()).last().copied(), Some(d.as_str()));
        assert!(c.list().is_empty());
    }

    #[test]
    fn drops_a_transient_one_that_wouldnt_show() {
        let mut c = center(NotificationSettings { quiet: true, ..NotificationSettings::default() });
        c.post(&mail(), Notice::new("Later").transient(true));
        c.configure(NotificationSettings::default());
        c.set_hooks(vec![hook("x", |_| Ok(HookResult::Silent))]);
        c.post(&mail(), Notice::new("Hushed").transient(true));
        assert!(shown(&c.take_events()).is_empty());
        assert!(c.list().is_empty());
    }

    #[test]
    fn lets_a_hook_make_one_transient_keeping_its_category() {
        let mut c = center(NotificationSettings::default());
        c.set_hooks(vec![hook("x", |n| {
            Ok(HookResult::Changed(Box::new(Notification { transient: true, category: Some("im.received".into()), ..n.clone() })))
        })]);
        c.post(&mail(), Notice::new("Hi"));
        let events = c.take_events();
        let first = shown(&events)[0];
        assert_eq!((first.transient, first.category.as_deref()), (true, Some("im.received")));
        assert!(c.list().is_empty());
    }

    #[test]
    fn ignores_what_it_doesnt_know_and_whats_already_done() {
        let mut c = center(NotificationSettings::default());
        c.remove("nope");
        c.close("nope");
        c.mark_seen();
        let id = c.post(&mail(), Notice::new("A"));
        c.post(&mail(), Notice::new("B"));
        c.close(&id);
        c.close(&id);
        c.mark_seen();
        assert_eq!(gone(&c.take_events()).len(), 2);
        assert_eq!(c.unseen(), 0);
    }

    #[test]
    fn lets_a_hook_drop_one_or_keep_its_tag_when_it_changes_it() {
        let mut c = center(NotificationSettings::default());
        c.set_hooks(vec![hook("x", |_| Ok(HookResult::Drop))]);
        c.post(&mail(), Notice::new("Dropped"));
        c.set_hooks(vec![
            hook("x", |n| Ok(HookResult::Changed(Box::new(Notification { title: format!("{}!", n.title), ..n.clone() })))),
            hook("y", |_| Ok(HookResult::Pass)),
        ]);
        c.post(&mail(), Notice::new("Kept").tag("t"));
        assert_eq!(c.list().iter().map(|n| (n.title.as_str(), n.tag.as_deref())).collect::<Vec<_>>(), [("Kept!", Some("t"))]);
        assert_eq!(shown(&c.take_events()).len(), 1);
    }

    #[test]
    fn quiet_hours_follow_the_clock_it_is_told() {
        let night = NotificationSettings { schedule: true, ..NotificationSettings::default() };
        let mut late = Center::new(|| Moment { at: 0, minute: 23 * 60 + 30 });
        late.configure(night.clone());
        late.post(&mail(), Notice::new("Late"));
        late.post(&mail(), Notice::new("Fire").urgency(Urgency::Urgent));
        let events = late.take_events();
        assert_eq!(shown(&events).iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["Fire"]);
        let mut c = center(night);
        c.post(&mail(), Notice::new("Noon"));
        assert_eq!(shown(&c.take_events()).len(), 1);
    }
}
