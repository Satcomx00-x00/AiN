//! What the cockpit shows the page: one `View`, sent whole on every change.

use serde::{Deserialize, Serialize};
use specta::Type;

/// How a tool call that needs a yes may be confirmed (ADR-0002 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Confirm {
    /// Creates or changes something: a spoken "oui" or a click.
    VoiceOrClick,
    /// Deletes, sends, pays, or is unknown: a click only.
    Click,
}

/// A tool call waiting for the user's yes.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    /// Answers name it: `answer(id, allow)`.
    pub id: u32,
    pub title: String,
    /// The tool's name (`Write`, `mcp__calendar__create_event`) when it may be allowed for good:
    /// the harness named it, and it doesn't delete, match a destructive keyword or run code.
    pub name: Option<String>,
    /// ACP's tool kind, e.g. "edit", "delete", "other".
    pub kind: String,
    pub confirm: Confirm,
    /// When it is refused unless answered, in ms since the Unix epoch.
    pub deadline: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Type)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    /// Launching the harness and opening its session.
    Starting,
    /// A prompt is running.
    Thinking,
    /// A tool call waits for the user's yes.
    Asking {
        ask: Ask,
    },
    /// The chosen harness (or its ACP adapter) isn't installed: `install` is the command to run.
    Missing {
        harness: String,
        install: String,
    },
    Failed {
        message: String,
    },
}

/// The talk shortcut (ADR-0002 §3), beside the session's phase: it may listen while a card waits.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Type)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Voice {
    #[default]
    Off,
    /// The shortcut is held; `level` is the microphone's loudness, 0 to 1.
    Listening {
        level: f32,
    },
    /// Turning what was said into text.
    Transcribing,
    /// The shortcut fired but the speech model isn't downloaded.
    NeedsModel,
    /// What was heard doesn't answer the card: neither yes nor no, or the card takes a click.
    Unanswered {
        heard: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ToolStatus {
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Entry {
    /// What the user asked.
    User {
        text: String,
    },
    /// The agent's answer, streamed: consecutive chunks are joined.
    Agent {
        text: String,
    },
    Tool {
        id: String,
        title: String,
        status: ToolStatus,
    },
    Plan {
        steps: Vec<Step>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct Step {
    pub text: String,
    pub done: bool,
}

/// Everything the page draws.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Type)]
pub struct View {
    pub phase: Phase,
    pub entries: Vec<Entry>,
    /// The harness's id while one is running.
    pub harness: Option<String>,
    pub voice: Voice,
}
