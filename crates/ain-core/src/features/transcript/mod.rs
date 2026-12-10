//! Transcript: what the computer plays (a video, a call, a chat app) written down as it is heard.
//! The system's sound is recorded in loopback (`loopback.rs`: WASAPI on Windows, a PipeWire stream
//! on the default sink on Linux; all in-process) and recognized by dictation's speech model, on
//! this machine, or by the AI provider the user picks (`crate::providers`).
//!
//! A worker thread owns the recording. It cuts the audio in short chunks, at pauses, so lines show up
//! a few seconds after they are said; a decoder thread recognizes each chunk and adds its line.
//! Silent chunks are skipped, so nothing is sent (or decoded) while nothing plays.

mod engine;
mod loopback;
mod text;

use std::{
    sync::{Arc, atomic::AtomicU64},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::common::{live::Live, worker::Worker};
use crate::{
    Core, Event, Res,
    popup::{self, ActionKind},
};

pub use text::Line;

const FEATURE: &str = "transcript";
/// The command whose shortcut starts and stops listening.
const COMMAND: &str = "transcript.toggle";
const TICK: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    /// Asked to listen on this computer, but dictation's speech model isn't downloaded.
    NeedsModel,
    Listening {
        level: f32,
        seconds: f32,
    },
    /// Stopped; the last chunk is being recognized.
    Finishing,
    Error {
        message: String,
    },
}

/// The phase, sent on every change (the level updates ~20×/s while listening).
#[derive(Debug, Clone, Serialize)]
pub struct PhaseChanged(pub Phase);
impl Event for PhaseChanged {}

/// The whole transcript, sent as each line is added and when it is cleared.
#[derive(Debug, Clone, Serialize)]
pub struct LinesChanged(pub Vec<Line>);
impl Event for LinesChanged {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Command {
    Start,
    Stop,
    Toggle,
    /// Forgets the lines heard so far.
    Clear,
}

/// Shared between the commands, the worker and the decoder threads.
struct Shared {
    phase: Live<Phase>,
    lines: Live<Vec<Line>>,
    /// Bumped by every start, so a stale decoder's lines are thrown away.
    session: AtomicU64,
}

impl Shared {
    fn publish(&self, app: &Core, phase: Phase) {
        if self.phase.set(phase.clone()) {
            PhaseChanged(phase).emit(app);
        }
    }

    fn update_lines(&self, app: &Core, edit: impl FnOnce(&mut Vec<Line>)) {
        let mut lines = self.lines.get();
        edit(&mut lines);
        if self.lines.set(lines.clone()) {
            LinesChanged(lines).emit(app);
        }
    }
}

/// The computer's sound, written down. `PhaseChanged` follows the listening; `LinesChanged` what was heard.
pub struct Transcript {
    shared: Arc<Shared>,
    worker: Worker<Command>,
}

impl Transcript {
    pub fn state(&self) -> Phase {
        self.shared.phase.get()
    }

    pub fn lines(&self) -> Vec<Line> {
        self.shared.lines.get()
    }

    pub fn control(&self, command: Command) -> Res<()> {
        self.worker.send(command)
    }
}

/// Each press of the shortcut starts or stops listening.
fn on_shortcut(app: &Core, action: &popup::Action) {
    if action.command != COMMAND || action.kind == ActionKind::Release {
        return;
    }
    if let Err(e) = app.state::<Transcript>().and_then(|transcript| transcript.worker.send(Command::Toggle)) {
        eprintln!("island: transcript: {e}");
    }
}

pub fn init(core: &Core) -> std::io::Result<Arc<Transcript>> {
    let shared = Arc::new(Shared { phase: Live::new(Phase::Idle), lines: Live::new(Vec::new()), session: AtomicU64::new(0) });
    let (handle, owned) = (core.clone(), Arc::clone(&shared));
    let worker = crate::common::worker::spawn("transcript", TICK, engine::Listener::default, move |listener, command| {
        listener.step(&handle, &owned, command)
    })?;
    let transcript = core.manage(Transcript { shared, worker });
    let handle = core.clone();
    popup::Action::listen_any(core, move |action| on_shortcut(&handle, action));
    Ok(transcript)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_serialize_for_the_page() {
        let json = serde_json::to_value(Phase::Listening { level: 0.5, seconds: 2.0 }).unwrap();
        assert_eq!(json, serde_json::json!({ "phase": "listening", "level": 0.5, "seconds": 2.0 }));
        assert_eq!(serde_json::to_value(Phase::NeedsModel).unwrap(), serde_json::json!({ "phase": "needsModel" }));
        assert_eq!(serde_json::to_value(Phase::Finishing).unwrap(), serde_json::json!({ "phase": "finishing" }));
    }

    #[test]
    fn commands_read_from_the_page() {
        assert_eq!(serde_json::from_value::<Command>(serde_json::json!("clear")).unwrap(), Command::Clear);
    }

    #[test]
    fn broadcasts_the_lines_as_they_change_and_forgets_them_on_clear() {
        let core = Core::new(crate::Paths::under(std::path::Path::new("unused")));
        let shared = Shared { phase: Live::new(Phase::Idle), lines: Live::new(Vec::new()), session: AtomicU64::new(0) };
        let (lines, phases) = (core.watch::<LinesChanged>(), core.watch::<PhaseChanged>());
        shared.update_lines(&core, |lines| text::add(lines, 1, "Hello."));
        shared.update_lines(&core, |lines| text::add(lines, 2, " "));
        assert_eq!(lines.try_recv().unwrap().0, [Line { at: 1, text: "Hello.".into() }]);
        assert!(lines.try_recv().is_err(), "a blank line changes nothing");
        shared.update_lines(&core, Vec::clear);
        assert!(lines.try_recv().unwrap().0.is_empty());
        shared.publish(&core, Phase::Finishing);
        shared.publish(&core, Phase::Finishing);
        assert_eq!(phases.try_recv().unwrap().0, Phase::Finishing);
        assert!(phases.try_recv().is_err(), "the same phase is told once");
    }
}
