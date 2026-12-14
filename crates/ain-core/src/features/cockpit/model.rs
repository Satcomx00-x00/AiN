//! What the cockpit shows the page: one `View`, sent whole on every change.

use serde::{Deserialize, Serialize};

/// How a tool call that needs a yes may be confirmed (ADR-0002 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Confirm {
    /// Creates or changes something: a spoken "oui" or a click.
    VoiceOrClick,
    /// Deletes, sends, pays, or is unknown: a click only.
    Click,
}

/// A tool call waiting for the user's yes.
#[derive(Debug, Clone, PartialEq, Serialize)]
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

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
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
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolStatus {
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// Something AiN says in the conversation, not the agent: it started over, for one.
    Note {
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub text: String,
    pub done: bool,
}

/// What a slash command is. The harness only says its name and what it does; which it is comes
/// from its own files (`discover`) or from how it is named.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SlashKind {
    /// A command: the harness's own, or a file of the user's or a plugin's.
    #[default]
    Command,
    /// A skill (a folder with a `SKILL.md`), which the harness lists among its commands.
    Skill,
    /// A prompt of an MCP server: `mcp__server__prompt`.
    Mcp,
}

/// A command the user can give the agent by typing `/` and its name, as the harness knows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Slash {
    /// Without the slash: `review`, `plugin:command`, `mcp__server__prompt`.
    pub name: String,
    pub description: String,
    /// What it takes after its name, when it takes something: `[message]`.
    pub hint: Option<String>,
    pub kind: SlashKind,
    /// Whether the running harness listed it, which is what says it will run. One only its files
    /// say is there is still offered: the harness may not have started yet, or load it later.
    pub advertised: bool,
}

/// Everything the page draws.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub phase: Phase,
    pub entries: Vec<Entry>,
    /// The harness's id while one is running.
    pub harness: Option<String>,
    pub voice: Voice,
    /// The commands the harness last listed, kept after its session ends: it lists them again,
    /// changed, whenever they change (a skill installed, a server connected) and at each start.
    pub commands: Vec<Slash>,
    /// Whose `commands` are.
    pub commands_harness: Option<String>,
    /// The harness the conversation shown belongs to, when it has one: it goes on with that one
    /// when the next prompt is asked, though none runs now.
    pub held: Option<String>,
    /// Its own id, in the list of kept conversations (empty until the harness has given it a session).
    pub held_id: Option<String>,
}
