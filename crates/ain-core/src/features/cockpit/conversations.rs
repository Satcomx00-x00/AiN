//! The conversations the cockpit had, kept on this computer: what was said and which session of
//! which harness it was, so that one comes back after the app restarts, after a harness fails or
//! its session idles away, and can be picked again from the list. One file each, and an index of
//! them that is only a convenience: it is made again from the files when it is missing or damaged.
//! Files are written whole to a name of their own and renamed over the old, so a crash leaves the
//! last complete one.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

use serde::{Deserialize, Serialize};

use super::model::Entry;

/// The most conversations kept: the oldest go first.
pub const MOST: usize = 60;
/// A conversation untouched for this long (in ms) is not brought back by itself when the app starts.
pub const STALE_AFTER: u64 = 14 * 24 * 60 * 60 * 1000;
/// How long the writer waits for more changes before it writes the last one.
const QUIET: Duration = Duration::from_millis(900);

/// What the list shows of a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub harness: String,
    /// This conversation's own id: its first session's, which it keeps while the harness gives it new ones.
    pub id: String,
    pub title: String,
    /// In ms since the Unix epoch.
    pub created: u64,
    pub updated: u64,
    /// What was said, asked and answered.
    pub messages: usize,
}

/// A conversation as it is kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(flatten)]
    pub summary: Summary,
    /// The harness's session to take up again: the last one it gave.
    pub session: String,
    pub entries: Vec<Entry>,
}

/// The title of a conversation: what was asked first, on one line.
pub fn title_of(entries: &[Entry]) -> String {
    const LONGEST: usize = 64;
    let asked = entries.iter().find_map(|entry| match entry {
        Entry::User { text } => Some(text.split_whitespace().collect::<Vec<_>>().join(" ")),
        _ => None,
    });
    match asked {
        Some(text) if text.chars().count() > LONGEST => format!("{}…", text.chars().take(LONGEST - 1).collect::<String>().trim_end()),
        Some(text) if !text.is_empty() => text,
        _ => "New chat".to_owned(),
    }
}

/// How many entries are things said by the user or the agent.
pub fn messages_in(entries: &[Entry]) -> usize {
    entries.iter().filter(|entry| matches!(entry, Entry::User { .. } | Entry::Agent { .. })).count()
}

/// A name for a file that is the same each time for the same conversation and safe to use: the
/// harness's id and the conversation's, the latter hashed when it has anything but plain characters.
fn stem(harness: &str, id: &str) -> String {
    let safe = |text: &str| !text.is_empty() && text.len() <= 64 && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let id = if safe(id) {
        id.to_owned()
    } else {
        // FNV-1a: no more than a name that doesn't change.
        let hash = id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
        format!("h{hash:016x}")
    };
    let harness: String = harness.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(24).collect();
    format!("{harness}.{id}")
}

/// The folder of conversations.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn file(&self, harness: &str, id: &str) -> PathBuf {
        self.dir.join(format!("{}.json", stem(harness, id)))
    }

    fn index(&self) -> PathBuf {
        self.dir.join("index.json")
    }

    /// Writes `bytes` to `path` whole: to a file beside it, then over it.
    fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
        let beside = path.with_extension("tmp");
        fs::write(&beside, bytes)?;
        fs::rename(&beside, path)
    }

    /// The conversations, the latest first. From the index; from the files when there is none that can be read.
    pub fn list(&self) -> Vec<Summary> {
        let mut found: Vec<Summary> =
            fs::read(self.index()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_else(|| self.rebuild());
        found.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
        found
    }

    /// The summaries read out of the files themselves.
    fn rebuild(&self) -> Vec<Summary> {
        let Ok(entries) = fs::read_dir(&self.dir) else { return Vec::new() };
        let found: Vec<Summary> = entries
            .flatten()
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json") && entry.file_name() != "index.json")
            .filter_map(|entry| fs::read(entry.path()).ok())
            .filter_map(|bytes| serde_json::from_slice::<Record>(&bytes).ok())
            .map(|record| record.summary)
            .collect();
        if !found.is_empty() {
            let _ = self.write_index(&found);
        }
        found
    }

    fn write_index(&self, summaries: &[Summary]) -> io::Result<()> {
        Self::write(&self.index(), &serde_json::to_vec(summaries).map_err(io::Error::other)?)
    }

    /// The conversation, whole; `None` when there is none, or its file can't be read.
    pub fn load(&self, harness: &str, id: &str) -> Option<Record> {
        serde_json::from_slice(&fs::read(self.file(harness, id)).ok()?).ok()
    }

    /// The conversation last touched, if it was within `STALE_AFTER` of `now`.
    pub fn latest(&self, now: u64) -> Option<Record> {
        let latest = self.list().into_iter().next()?;
        if now.saturating_sub(latest.updated) > STALE_AFTER {
            return None;
        }
        self.load(&latest.harness, &latest.id)
    }

    /// Keeps `record`, in place of the one before it, and forgets the oldest beyond `MOST`.
    pub fn save(&self, record: &Record) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        Self::write(&self.file(&record.summary.harness, &record.summary.id), &serde_json::to_vec(record).map_err(io::Error::other)?)?;
        let mut all: Vec<Summary> =
            self.list().into_iter().filter(|other| !(other.harness == record.summary.harness && other.id == record.summary.id)).collect();
        all.push(record.summary.clone());
        all.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
        for old in all.split_off(all.len().min(MOST)) {
            let _ = fs::remove_file(self.file(&old.harness, &old.id));
        }
        self.write_index(&all)
    }

    /// Forgets a conversation.
    pub fn delete(&self, harness: &str, id: &str) -> io::Result<()> {
        match fs::remove_file(self.file(harness, id)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let rest: Vec<Summary> = self.list().into_iter().filter(|other| !(other.harness == harness && other.id == id)).collect();
        self.write_index(&rest)
    }
}

/// Writes records in the background: of the changes that come close together, the last. Dropping it
/// writes the one it has and ends the thread.
pub struct Keeper(mpsc::Sender<Record>);

impl Keeper {
    /// `enabled` is asked before each write: the user may turn keeping conversations off at any time.
    pub fn spawn(store: Store, enabled: impl Fn() -> bool + Send + 'static) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Record>();
        std::thread::Builder::new().name("cockpit-conversations".into()).spawn(move || {
            while let Ok(mut record) = rx.recv() {
                let mut open = true;
                while open {
                    match rx.recv_timeout(QUIET) {
                        Ok(newer) => record = newer,
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => open = false,
                    }
                }
                if enabled()
                    && let Err(e) = store.save(&record)
                {
                    eprintln!("ain: cockpit: couldn't keep the conversation: {e}");
                }
            }
        })?;
        Ok(Self(tx))
    }

    pub fn keep(&self, record: Record) {
        let _ = self.0.send(record);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::cockpit::model::{Step, ToolStatus};

    /// A folder for a test, removed with it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("ain-conversations-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }

        fn store(&self) -> Store {
            Store::new(&self.0)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn record(harness: &str, id: &str, updated: u64, asked: &str) -> Record {
        let entries = vec![
            Entry::User { text: asked.into() },
            Entry::Tool { id: "t".into(), title: "ls".into(), status: ToolStatus::Done },
            Entry::Plan { steps: vec![Step { text: "look".into(), done: true }] },
            Entry::Agent { text: "done".into() },
            Entry::Note { text: "started over".into() },
        ];
        Record {
            summary: Summary {
                harness: harness.into(),
                id: id.into(),
                title: title_of(&entries),
                created: 1,
                updated,
                messages: messages_in(&entries),
            },
            session: format!("{id}-2"),
            entries,
        }
    }

    #[test]
    fn keeps_a_conversation_whole_and_lists_the_latest_first() {
        let folder = Folder::new("whole");
        let store = folder.store();
        assert!(store.list().is_empty() && store.load("claude", "a").is_none(), "nothing yet is not an error");
        let (first, second) = (record("claude", "a", 10, "first"), record("codex", "b", 20, "second"));
        store.save(&first).unwrap();
        store.save(&second).unwrap();
        assert_eq!(store.list().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        assert_eq!(store.load("claude", "a"), Some(first.clone()), "every kind of entry comes back as it was");
        // Saved again, it is the same conversation, newer.
        let newer = Record { summary: Summary { updated: 30, ..first.summary.clone() }, ..first };
        store.save(&newer).unwrap();
        assert_eq!(store.list().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(store.list().len(), 2);
    }

    #[test]
    fn forgets_a_conversation_and_keeps_only_the_most_recent_ones() {
        let folder = Folder::new("forget");
        let store = folder.store();
        store.save(&record("claude", "a", 1, "x")).unwrap();
        store.delete("claude", "a").unwrap();
        store.delete("claude", "never-there").unwrap();
        assert!(store.list().is_empty() && store.load("claude", "a").is_none());
        for at in 0..(MOST + 3) {
            store.save(&record("claude", &format!("c{at}"), at as u64 + 1, "x")).unwrap();
        }
        let kept = store.list();
        assert_eq!(kept.len(), MOST);
        assert_eq!(kept[0].id, format!("c{}", MOST + 2), "the latest stay");
        assert!(store.load("claude", "c0").is_none(), "and the oldest files go with them");
    }

    #[test]
    fn finds_its_conversations_again_when_the_index_is_gone_or_damaged() {
        let folder = Folder::new("recover");
        let store = folder.store();
        store.save(&record("claude", "a", 5, "x")).unwrap();
        store.save(&record("opencode", "b", 9, "y")).unwrap();
        fs::write(folder.0.join("index.json"), b"{ not json").unwrap();
        assert_eq!(store.list().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        fs::remove_file(folder.0.join("index.json")).unwrap();
        assert_eq!(store.list().len(), 2, "and it writes the index again");
        assert!(folder.0.join("index.json").is_file());
        // A conversation file damaged is one conversation lost, not the list.
        fs::write(folder.0.join(format!("{}.json", stem("claude", "a"))), b"\0\0").unwrap();
        fs::remove_file(folder.0.join("index.json")).unwrap();
        assert_eq!(store.list().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["b"]);
    }

    #[test]
    fn brings_back_the_latest_unless_it_is_long_stale() {
        let folder = Folder::new("latest");
        let store = folder.store();
        assert!(store.latest(1_000).is_none());
        store.save(&record("claude", "a", 1_000, "x")).unwrap();
        assert_eq!(store.latest(2_000).map(|r| r.summary.id), Some("a".into()));
        assert!(store.latest(1_000 + STALE_AFTER + 1).is_none());
    }

    #[test]
    fn names_files_the_same_way_each_time_whatever_the_ids_hold() {
        assert_eq!(stem("claude", "sess_01-A"), "claude.sess_01-A");
        let odd = stem("claude", "../../etc/passwd");
        assert!(odd.starts_with("claude.h") && !odd.contains('/') && !odd.contains(".."));
        assert_eq!(odd, stem("claude", "../../etc/passwd"));
        assert_ne!(odd, stem("claude", "../../etc/passw"));
        assert!(!stem("../x", "id").contains('/'));
    }

    #[test]
    fn titles_a_conversation_by_what_was_asked_first() {
        assert_eq!(title_of(&[]), "New chat");
        assert_eq!(title_of(&[Entry::User { text: "  list\nthe   files ".into() }]), "list the files");
        let long = "word ".repeat(40);
        let title = title_of(&[Entry::Agent { text: "hi".into() }, Entry::User { text: long }]);
        assert!(title.chars().count() <= 64 && title.ends_with('…'));
    }

    #[test]
    fn the_keeper_writes_the_last_of_the_changes_that_come_close_together() {
        let folder = Folder::new("keeper");
        let keeper = Keeper::spawn(folder.store(), || true).unwrap();
        for at in 0..5 {
            keeper.keep(record("claude", "a", at + 1, &format!("ask {at}")));
        }
        drop(keeper);
        // Dropping it writes the last one it has.
        let mut kept = None;
        for _ in 0..100 {
            kept = folder.store().load("claude", "a");
            if kept.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(kept.map(|r| r.summary.title), Some("ask 4".into()));
    }

    #[test]
    fn the_keeper_writes_nothing_while_keeping_is_off() {
        let folder = Folder::new("off");
        let keeper = Keeper::spawn(folder.store(), || false).unwrap();
        keeper.keep(record("claude", "a", 1, "x"));
        drop(keeper);
        std::thread::sleep(Duration::from_millis(1_300));
        assert!(folder.store().list().is_empty());
    }
}
