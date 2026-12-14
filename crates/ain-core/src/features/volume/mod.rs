//! Volume: the default output (for the pop-up on volume keys), plus a mixer of every source —
//! active output devices and the apps playing on them — each with its level and mute.
//! Windows uses Core Audio (`windows.rs`), Linux the PulseAudio API PipeWire provides (`linux.rs`).

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, target_os = "linux"))]
mod mixer;
#[cfg(windows)]
mod windows;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::common::{live::Live, worker::Worker};
use crate::{Core, Error, Event, Res};

/// Fast enough that the collapsed pill reacts to volume keys right away.
const POLL: Duration = Duration::from_millis(100);
/// Whether this platform has a backend at all; without one, changes say so instead of doing nothing.
const SUPPORTED: bool = cfg!(any(windows, target_os = "linux"));
/// Polls between checks for a new default output device (~2 s).
const DEVICE_CHECK_EVERY: u32 = 20;
/// Polls between mixer refreshes (~1 s) while someone looks at the mixer; enumerating every session
/// is far heavier than one volume read.
const SOURCES_EVERY: u32 = 10;
/// Polls between mixer refreshes (~10 s) while nobody does: the list is only read when it is shown.
const SOURCES_IDLE_EVERY: u32 = 100;
/// Polls a call to `Volume::watch` keeps the mixer fresh for (~3 s): whoever shows it calls again
/// each second, and nobody has to say when they stop.
const WATCH_FOR: u32 = 30;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Output {
    /// 0–1, rounded to whole percent so tiny float noise doesn't count as a change.
    pub level: f32,
    pub muted: bool,
    pub device: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Device,
    App,
}

/// Something with its own volume: an output device, or an app (all its audio streams together).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// "device:<device id>" or "app:<program name, lowercase>".
    pub id: String,
    pub kind: SourceKind,
    pub name: String,
    pub level: f32,
    pub muted: bool,
    /// The default output device.
    pub default: bool,
    /// For apps: currently making sound.
    pub active: bool,
}

/// The default output now (none when unavailable), sent whenever it changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputChanged(pub Option<Output>);
impl crate::Event for OutputChanged {}

/// Every mixable source, sent whenever the list or a level changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourcesChanged(pub Vec<Source>);
impl crate::Event for SourcesChanged {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    Level(f32),
    Muted(bool),
}

/// A change for one source; `None` targets the default output device.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub source: Option<String>,
    pub change: Change,
}

/// A platform's audio API, owned by the worker thread.
pub trait Backend {
    /// The default output and how loud it is right now (0–1).
    fn read(&mut self) -> Option<(Output, f32)>;
    /// Every device and app, sorted for display.
    fn sources(&mut self) -> Vec<Source>;
    /// Changes one source by id, or the default output for `None`.
    fn apply(&mut self, source: Option<&str>, change: Change);
    /// Follows a new default device; false when the backend is gone and should be reopened.
    fn refresh(&mut self) -> bool;
}

/// The worker's backend, when it has one.
type Slot = Option<Box<dyn Backend>>;

/// This platform's backend, or `None` where there is none (or no audio device right now).
fn open() -> Slot {
    #[cfg(windows)]
    return windows::Endpoint::new().map(|e| Box::new(e) as Box<dyn Backend>);
    #[cfg(target_os = "linux")]
    return linux::Pulse::new().map(|p| Box::new(p) as Box<dyn Backend>);
    #[cfg(not(any(windows, target_os = "linux")))]
    None
}

#[derive(Default)]
struct Shared {
    output: Live<Option<Output>>,
    peak: Live<f32>,
    sources: Live<Vec<Source>>,
    /// Polls left of being watched; zero when nobody shows the mixer.
    lease: AtomicU32,
    /// The mixer is out of date: it was not watched, and now is.
    stale: AtomicBool,
}

/// What changed in one poll, to announce.
#[derive(Debug, Default, PartialEq)]
struct Changes {
    output: Option<Option<Output>>,
    sources: Option<Vec<Source>>,
}

impl Shared {
    /// Someone shows the mixer: it is read every second for the next few, and now if it was not.
    fn watch(&self) {
        if self.lease.swap(WATCH_FOR, Ordering::Relaxed) == 0 {
            self.stale.store(true, Ordering::Relaxed);
        }
    }

    /// Whether the mixer is due: every `SOURCES_EVERY` polls while watched, every
    /// `SOURCES_IDLE_EVERY` otherwise, and at once when the watching starts. Ages the lease.
    fn sources_due(&self, polls: u32) -> bool {
        let left = self.lease.load(Ordering::Relaxed);
        // Losing the race to a `watch` leaves the lease full, which is what that call wanted.
        let _ = self.lease.compare_exchange(left, left.saturating_sub(1), Ordering::Relaxed, Ordering::Relaxed);
        let watched = left > 0;
        let started = self.stale.swap(false, Ordering::Relaxed);
        started || polls.is_multiple_of(if watched { SOURCES_EVERY } else { SOURCES_IDLE_EVERY })
    }

    /// One worker tick (`polls` counts them): follows a new default device, reopening the backend
    /// when it's gone; applies `command`; re-reads the output, and the sources after a command or
    /// every `SOURCES_EVERY` polls. With no backend, there is no output and nothing to mix.
    fn poll(&self, backend: &mut Slot, open: impl Fn() -> Slot, polls: u32, command: Option<Command>) -> Changes {
        if polls.is_multiple_of(DEVICE_CHECK_EVERY) && !backend.as_mut().is_some_and(|b| b.refresh()) {
            *backend = open();
        }
        let Some(b) = backend.as_mut() else {
            self.peak.set(0.0);
            return Changes { output: self.output.set(None).then_some(None), sources: self.sources.set(Vec::new()).then(Vec::new) };
        };
        let commanded = command.is_some();
        if let Some(Command { source, change }) = command {
            b.apply(source.as_deref(), change);
        }
        let (output, peak) = b.read().map_or((None, 0.0), |(o, p)| (Some(o), p));
        self.peak.set(peak);
        let output = self.output.set(output.clone()).then_some(output);
        let sources = (self.sources_due(polls) || commanded).then(|| b.sources()).filter(|s| self.sources.set(s.clone()));
        Changes { output, sources }
    }
}

/// The default output and what plays through it. `OutputChanged` and `SourcesChanged` say when
/// they change.
pub struct Volume {
    shared: Arc<Shared>,
    worker: Worker<Command>,
}

impl Volume {
    pub fn state(&self) -> Option<Output> {
        self.shared.output.get()
    }

    /// Current loudness of the default output, 0–1 (always 0 where the OS has no cheap meter).
    pub fn peak(&self) -> f32 {
        self.shared.peak.get()
    }

    /// Says the mixer is on screen. It is read often only while this is called, about once a second.
    pub fn watch(&self) {
        self.shared.watch();
    }

    /// Every source that can be mixed.
    pub fn sources(&self) -> Vec<Source> {
        self.shared.sources.get()
    }

    fn send(&self, command: Command) -> Res<()> {
        if !SUPPORTED {
            return Err(Error::Unsupported);
        }
        self.worker.send(command)
    }

    /// Sets a source's level (0–1), or the output's when `source` is `None`.
    pub fn set_level(&self, source: Option<String>, level: f32) -> Res<()> {
        self.send(Command { source, change: Change::Level(level.clamp(0.0, 1.0)) })
    }

    pub fn set_muted(&self, source: Option<String>, muted: bool) -> Res<()> {
        self.send(Command { source, change: Change::Muted(muted) })
    }
}

fn spawn(app: Core, shared: Arc<Shared>) -> std::io::Result<Worker<Command>> {
    let mut polls = 0u32;
    crate::common::worker::spawn("volume", POLL, open, move |backend, command: Option<Command>| {
        polls = polls.wrapping_add(1);
        let changes = shared.poll(backend, open, polls, command);
        if let Some(output) = changes.output {
            OutputChanged(output).emit(&app);
        }
        if let Some(sources) = changes.sources {
            SourcesChanged(sources).emit(&app);
        }
    })
}

pub fn init(core: &Core) -> std::io::Result<Volume> {
    let shared = Arc::new(Shared::default());
    // The first few seconds are watched, so the list is there when the mixer is first shown.
    shared.watch();
    let worker = spawn(core.clone(), Arc::clone(&shared))?;
    Ok(Volume { shared, worker })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// A backend that records calls and reads back what it was set to.
    struct Fake {
        log: Arc<Mutex<Vec<String>>>,
        level: f32,
        healthy: bool,
    }

    impl Backend for Fake {
        fn read(&mut self) -> Option<(Output, f32)> {
            self.log.lock().unwrap().push("read".into());
            Some((Output { level: self.level, muted: false, device: "Speakers".into() }, 0.3))
        }
        fn sources(&mut self) -> Vec<Source> {
            self.log.lock().unwrap().push("sources".into());
            vec![Source {
                id: "device:1".into(),
                kind: SourceKind::Device,
                name: "Speakers".into(),
                level: self.level,
                muted: false,
                default: true,
                active: true,
            }]
        }
        fn apply(&mut self, source: Option<&str>, change: Change) {
            self.log.lock().unwrap().push(format!("apply {source:?}"));
            if let Change::Level(level) = change {
                self.level = level;
            }
        }
        fn refresh(&mut self) -> bool {
            self.healthy
        }
    }

    fn fake(level: f32, healthy: bool) -> (Slot, Arc<Mutex<Vec<String>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        (Some(Box::new(Fake { log: Arc::clone(&log), level, healthy })), log)
    }

    const NEVER: fn() -> Slot = || panic!("reopened without reason");

    #[test]
    fn applies_a_command_before_reading_and_refreshes_the_mixer_at_once() {
        let shared = Shared::default();
        let (mut backend, log) = fake(0.2, true);
        let command = Command { source: None, change: Change::Level(0.6) };
        let changes = shared.poll(&mut backend, NEVER, 1, Some(command));
        assert_eq!(*log.lock().unwrap(), ["apply None", "read", "sources"]);
        assert_eq!(changes.output.flatten().map(|o| o.level), Some(0.6));
        assert_eq!(changes.sources.map(|s| s[0].level), Some(0.6));
        assert_eq!(shared.peak.get(), 0.3);
    }

    #[test]
    fn announces_only_what_changed_and_lists_sources_only_now_and_then() {
        let shared = Shared::default();
        shared.watch();
        shared.stale.store(false, Ordering::Relaxed);
        let (mut backend, log) = fake(0.5, true);
        assert!(shared.poll(&mut backend, NEVER, 1, None).output.is_some(), "the first reading is news");
        assert_eq!(shared.poll(&mut backend, NEVER, 2, None), Changes::default());
        assert!(!log.lock().unwrap().contains(&"sources".to_string()));
        let changes = shared.poll(&mut backend, NEVER, SOURCES_EVERY, None);
        assert!(changes.sources.is_some(), "watched, the mixer is re-read every SOURCES_EVERY polls");
        assert_eq!(shared.poll(&mut backend, NEVER, SOURCES_EVERY * 2, None), Changes::default(), "same sources: nothing to say");
    }

    #[test]
    fn leaves_the_mixer_be_while_nobody_shows_it_and_reads_it_at_once_when_shown() {
        let shared = Shared::default();
        let (mut backend, log) = fake(0.5, true);
        let sources_read = || log.lock().unwrap().iter().filter(|call| *call == "sources").count();
        shared.poll(&mut backend, NEVER, 1, None);
        for polls in 2..SOURCES_IDLE_EVERY {
            shared.poll(&mut backend, NEVER, polls, None);
        }
        assert_eq!(sources_read(), 0, "unwatched, not even every SOURCES_EVERY polls");
        shared.poll(&mut backend, NEVER, SOURCES_IDLE_EVERY, None);
        assert_eq!(sources_read(), 1, "but now and then");
        shared.watch();
        assert!(shared.poll(&mut backend, NEVER, SOURCES_IDLE_EVERY + 1, None).sources.is_none(), "the same list is not news");
        assert_eq!(sources_read(), 2, "the first poll after the mixer is shown reads it");
    }

    #[test]
    fn the_watch_runs_out_when_nobody_calls_it_again() {
        let shared = Shared::default();
        shared.watch();
        shared.stale.store(false, Ordering::Relaxed);
        for polls in 1..=WATCH_FOR {
            assert!(shared.sources_due(polls) == polls.is_multiple_of(SOURCES_EVERY), "watched at poll {polls}");
        }
        assert!(!shared.sources_due(WATCH_FOR + SOURCES_EVERY - WATCH_FOR % SOURCES_EVERY), "then back to the slow pace");
    }

    #[test]
    fn reopens_a_lost_backend_on_the_device_check() {
        let shared = Shared::default();
        let (mut backend, _) = fake(0.5, false);
        shared.poll(&mut backend, NEVER, 1, None);
        let (fresh, fresh_log) = fake(0.9, true);
        let fresh = Mutex::new(fresh);
        let changes = shared.poll(&mut backend, || fresh.lock().unwrap().take(), DEVICE_CHECK_EVERY, None);
        assert_eq!(changes.output.flatten().map(|o| o.level), Some(0.9));
        assert!(fresh_log.lock().unwrap().contains(&"read".to_string()));
    }

    #[test]
    fn with_no_backend_left_the_output_goes_away_instead_of_going_stale() {
        let shared = Shared::default();
        let (mut backend, _) = fake(0.5, false);
        shared.watch();
        shared.poll(&mut backend, NEVER, SOURCES_EVERY, None);
        assert!(shared.output.get().is_some() && !shared.sources.get().is_empty());
        let changes = shared.poll(&mut backend, || None, DEVICE_CHECK_EVERY, None);
        assert_eq!(changes, Changes { output: Some(None), sources: Some(Vec::new()) });
        assert!(backend.is_none());
        assert_eq!(shared.poll(&mut backend, || None, DEVICE_CHECK_EVERY + 1, None), Changes::default(), "said once");
    }

    #[test]
    fn retries_opening_on_each_device_check_until_it_works() {
        let shared = Shared::default();
        let mut backend: Slot = None;
        let tries = Mutex::new(0);
        let open = || {
            *tries.lock().unwrap() += 1;
            None
        };
        shared.poll(&mut backend, open, 1, None);
        shared.poll(&mut backend, open, DEVICE_CHECK_EVERY, None);
        shared.poll(&mut backend, open, DEVICE_CHECK_EVERY * 2, None);
        assert_eq!(*tries.lock().unwrap(), 2, "only on device checks, not every 100 ms");
    }
}
