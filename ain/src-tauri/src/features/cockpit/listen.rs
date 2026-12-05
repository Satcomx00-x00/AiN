//! Talking to the cockpit (ADR-0002 §3): hold the shortcut, speak, let go. The speech pipeline is
//! dictation's (microphone → `chunk::Chunker` → `speech::Recognizer`), with the cockpit as its
//! sink: what was said becomes the prompt, or answers the card waiting for a yes.
//!
//! A worker thread owns the microphone stream, as in dictation; a decoder thread recognizes the
//! chunks while the user speaks and hands the text to the session over its input channel.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::Instant,
};

use serde::Deserialize;
use specta::Type;
use tauri::AppHandle;
use tokio::sync::mpsc::UnboundedSender;

use super::{
    FEATURE,
    model::{Confirm, Phase, Voice},
    session::{Input, Prompt, Shared},
    voice,
};
use crate::{
    common::{
        lock,
        microphone::{self, Captured},
        speech::{self, Recognizer, chunk},
    },
    shell::{
        popup::ActionKind,
        providers::{self, Engine},
        settings,
    },
};

/// An instruction is short: a shortcut held longer was forgotten.
const MAX_SECONDS: f32 = 120.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Command {
    Start,
    Stop,
    Toggle,
}

/// What the talk shortcut means: held, it listens until let go; run from a button, each tap toggles.
pub fn command_for(kind: ActionKind) -> Command {
    match kind {
        ActionKind::Press => Command::Start,
        ActionKind::Release => Command::Stop,
        ActionKind::Tap => Command::Toggle,
    }
}

/// What pressing the shortcut does in `phase`: while the harness works, it stops the turn rather
/// than listen (ADR-0002 §4); otherwise it listens for an instruction, or for an answer to the card.
pub fn cancels(phase: &Phase) -> bool {
    matches!(phase, Phase::Starting | Phase::Thinking)
}

/// Where what was heard goes, given the phase once it is recognized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// Silence, or nothing recognized.
    Nothing,
    Prompt(String),
    Answer {
        id: u32,
        allow: bool,
    },
    /// Neither a yes nor a no, or a yes to a card that takes a click: the card keeps waiting.
    Unanswered(String),
}

/// Routes `heard`. A spoken "oui" allows only a change the policy lets voice confirm; a "non"
/// refuses any card, since refusing never acts.
pub fn route(phase: &Phase, heard: &str) -> Heard {
    let heard = heard.trim();
    if heard.is_empty() {
        return Heard::Nothing;
    }
    match phase {
        Phase::Asking { ask } => match (voice::answer(heard), ask.confirm) {
            (Some(false), _) => Heard::Answer { id: ask.id, allow: false },
            (Some(true), Confirm::VoiceOrClick) => Heard::Answer { id: ask.id, allow: true },
            _ => Heard::Unanswered(heard.to_owned()),
        },
        // A typed prompt started meanwhile: one turn at a time.
        Phase::Starting | Phase::Thinking => Heard::Unanswered(heard.to_owned()),
        Phase::Idle | Phase::Missing { .. } | Phase::Failed { .. } => Heard::Prompt(heard.to_owned()),
    }
}

/// What the worker and its decoders share with the rest of the cockpit.
#[derive(Clone)]
pub struct Talk {
    pub app: AppHandle,
    pub shared: Arc<Shared>,
    pub inputs: UnboundedSender<Input>,
    /// Bumped by every start, so a stale decoder's text is thrown away.
    pub generation: Arc<AtomicU64>,
}

impl Talk {
    /// Hands `heard` to the session, or shows it was left unanswered.
    fn deliver(&self, heard: &str) {
        let (voice, input) = match route(&self.shared.phase(), heard) {
            Heard::Nothing => (Voice::Off, None),
            Heard::Prompt(text) => (Voice::Off, Some(Input::Prompt(Prompt::spoken(text)))),
            Heard::Answer { id, allow } => (Voice::Off, Some(Input::Answer { id, allow })),
            Heard::Unanswered(heard) => (Voice::Unanswered { heard }, None),
        };
        self.shared.voice(voice);
        if let Some(input) = input {
            let _ = self.inputs.send(input);
        }
    }
}

/// One utterance being recorded.
struct Session {
    stream: cpal::Stream,
    captured: Captured,
    rate: u32,
    chunker: chunk::Chunker,
    chunks: Sender<Vec<f32>>,
    /// Tells the decoder the utterance ended (rather than being dropped).
    finished: Sender<()>,
    started: Instant,
}

#[derive(Default)]
pub struct Mic {
    session: Option<Session>,
}

impl Mic {
    pub fn step(&mut self, talk: &Talk, command: Option<Command>) {
        let listening = self.session.is_some();
        match command {
            Some(Command::Start | Command::Toggle) if !listening => self.press(talk),
            Some(Command::Stop | Command::Toggle) if listening => self.stop(talk),
            Some(_) => {}
            None => self.pump(talk),
        }
    }

    fn press(&mut self, talk: &Talk) {
        // Talking interrupts a reply being read, as typing does.
        let _ = crate::features::tts::hush(&talk.app);
        if cancels(&talk.shared.phase()) {
            let _ = talk.inputs.send(Input::Cancel);
            return;
        }
        if let Err(message) = self.start(talk) {
            talk.shared.voice(message);
        }
    }

    /// Opens the microphone and a decoder; the error is the voice state to show instead.
    fn start(&mut self, talk: &Talk) -> Result<(), Voice> {
        let error = |message: String| Voice::Error { message };
        let settings = settings::current(&talk.app);
        let engine = providers::chosen(&settings, FEATURE).map_err(error)?;
        let models = speech::models(&talk.app).ok_or_else(|| error("Speech isn't available".into()))?;
        if engine == Engine::Local && !models.ready() {
            return Err(Voice::NeedsModel);
        }
        let captured = Captured::default();
        let (stream, rate) = microphone::open(microphone::chosen(&settings).as_deref(), Arc::clone(&captured)).map_err(error)?;
        let id = talk.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let (chunks, chunks_rx) = mpsc::channel();
        let (finished, finished_rx) = mpsc::channel();
        let chunker = chunk::Chunker::new(chunk::RATE, models.chosen().0.chunk_seconds);
        let decoding = talk.clone();
        // The decoder loads the model while the user speaks.
        std::thread::Builder::new()
            .name("cockpit-decode".into())
            .spawn(move || decode(decoding, id, engine, models, chunks_rx, finished_rx))
            .map_err(|e| error(e.to_string()))?;
        self.session = Some(Session { stream, captured, rate, chunker, chunks, finished, started: Instant::now() });
        talk.shared.voice(Voice::Listening { level: 0.0 });
        Ok(())
    }

    /// Moves recorded audio along to the decoder and shows the level.
    fn pump(&mut self, talk: &Talk) {
        let Some(session) = &mut self.session else { return };
        let raw = std::mem::take(&mut *lock(&session.captured));
        let audio = chunk::resample(&raw, session.rate, chunk::RATE);
        for ready in session.chunker.push(&audio) {
            let _ = session.chunks.send(ready);
        }
        // Rounded so the view only changes when something visible does.
        let level = (chunk::level(&audio) * 20.0).round() / 20.0;
        talk.shared.voice(Voice::Listening { level });
        if session.started.elapsed().as_secs_f32() >= MAX_SECONDS {
            self.stop(talk);
        }
    }

    fn stop(&mut self, talk: &Talk) {
        self.pump(talk);
        let Some(Session { stream, mut chunker, chunks, finished, .. }) = self.session.take() else { return };
        drop(stream);
        if let Some(rest) = chunker.flush() {
            let _ = chunks.send(rest);
        }
        let _ = finished.send(());
        talk.shared.voice(Voice::Transcribing);
    }
}

/// Recognizes chunks as they come; once the utterance ends, delivers its text (unless a newer one
/// started meanwhile).
fn decode(talk: Talk, id: u64, engine: Engine, models: Arc<speech::SpeechModels>, chunks: Receiver<Vec<f32>>, finished: Receiver<()>) {
    let current = || talk.generation.load(Ordering::SeqCst) == id;
    let local = engine == Engine::Local;
    let recognizer = match Recognizer::open(&models, engine) {
        Ok(r) => r,
        Err(message) => return talk.shared.voice(Voice::Error { message }),
    };
    let mut parts = Vec::new();
    let mut failed = None;
    for samples in chunks {
        if failed.is_none() {
            match recognizer.transcribe(&samples) {
                Ok(text) => parts.push(text),
                Err(message) => failed = Some(message),
            }
        }
    }
    if local {
        models.touch();
    }
    if finished.try_recv().is_err() || !current() {
        return;
    }
    match failed {
        Some(message) => talk.shared.voice(Voice::Error { message }),
        None => talk.deliver(&chunk::join(&parts)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::cockpit::model::Ask;

    fn asking(confirm: Confirm) -> Phase {
        Phase::Asking { ask: Ask { id: 7, title: "Write hello.txt".into(), name: None, kind: "edit".into(), confirm, deadline: 0.0 } }
    }

    #[test]
    fn held_it_listens_until_let_go() {
        assert_eq!(command_for(ActionKind::Press), Command::Start);
        assert_eq!(command_for(ActionKind::Release), Command::Stop);
        assert_eq!(command_for(ActionKind::Tap), Command::Toggle);
    }

    #[test]
    fn pressing_while_it_works_stops_the_turn() {
        assert!(cancels(&Phase::Starting));
        assert!(cancels(&Phase::Thinking));
        assert!(!cancels(&Phase::Idle));
        assert!(!cancels(&asking(Confirm::Click)), "a card waits: listen for its answer");
        assert!(!cancels(&Phase::Failed { message: "x".into() }));
    }

    #[test]
    fn what_is_said_becomes_the_prompt() {
        assert_eq!(route(&Phase::Idle, " Ajoute un déjeuner demain à midi "), Heard::Prompt("Ajoute un déjeuner demain à midi".into()));
        assert_eq!(route(&Phase::Failed { message: "x".into() }, "retry"), Heard::Prompt("retry".into()));
        assert_eq!(route(&Phase::Idle, "  "), Heard::Nothing);
        assert_eq!(route(&Phase::Thinking, "and this"), Heard::Unanswered("and this".into()));
    }

    #[test]
    fn a_spoken_yes_allows_only_what_voice_may_confirm() {
        assert_eq!(route(&asking(Confirm::VoiceOrClick), "Oui."), Heard::Answer { id: 7, allow: true });
        assert_eq!(route(&asking(Confirm::Click), "Oui."), Heard::Unanswered("Oui.".into()));
    }

    #[test]
    fn a_spoken_no_refuses_any_card() {
        assert_eq!(route(&asking(Confirm::VoiceOrClick), "Non"), Heard::Answer { id: 7, allow: false });
        assert_eq!(route(&asking(Confirm::Click), "non merci"), Heard::Answer { id: 7, allow: false });
    }

    #[test]
    fn anything_else_leaves_the_card_waiting() {
        assert_eq!(route(&asking(Confirm::VoiceOrClick), "oui mais non"), Heard::Unanswered("oui mais non".into()));
        assert_eq!(route(&asking(Confirm::VoiceOrClick), ""), Heard::Nothing);
    }
}
