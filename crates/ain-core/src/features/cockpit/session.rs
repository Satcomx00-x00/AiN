//! One harness process and its ACP session: prompts in, the conversation and permission requests
//! out. Generic over the transport, so tests drive it against an agent in the same process.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use agent_client_protocol::{
    Agent, ConnectTo,
    schema::ProtocolVersion,
    v1::schema::{
        CancelNotification, ContentBlock, InitializeRequest, McpServer, NewSessionRequest, PermissionOption, PermissionOptionKind,
        PromptRequest, RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse, ResumeSessionRequest,
        SelectedPermissionOutcome, SessionId, SessionModeId, SessionModeState, SessionNotification, SetSessionModeRequest, StopReason,
        TextContent,
    },
};
use tokio::sync::{Mutex as AsyncMutex, mpsc, oneshot};

use super::{
    mcp,
    model::{Ask, Entry, Phase, View, Voice},
    policy::{Gate, Policy},
    transcript::Transcript,
    voice,
};

/// Where the view goes on every change: the Tauri event, or a test's log.
pub trait Sink: Send + Sync + 'static {
    fn show(&self, view: View);
    /// Reads a reply aloud: the answer to a spoken prompt (ADR-0002 §3).
    fn say(&self, _text: &str) {}
}

/// What to ask the harness, and whether it was said rather than typed: a spoken prompt's reply
/// is read aloud.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub text: String,
    pub spoken: bool,
}

impl Prompt {
    pub fn spoken(text: impl Into<String>) -> Self {
        Self { text: text.into(), spoken: true }
    }
}

/// A typed prompt.
impl From<&str> for Prompt {
    fn from(text: &str) -> Self {
        Self { text: text.to_owned(), spoken: false }
    }
}

impl From<String> for Prompt {
    fn from(text: String) -> Self {
        Self { text, spoken: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Prompt(Prompt),
    /// Stops the running prompt (pressing the shortcut again).
    Cancel,
    Answer {
        id: u32,
        allow: bool,
    },
    /// Ends the session and the harness; the next prompt starts both afresh.
    Reset,
}

pub type Inputs = Arc<AsyncMutex<mpsc::UnboundedReceiver<Input>>>;

/// Tools allowed for good, as `harness:tool name` (ADR-0002 §4). Settings changes it while a
/// session runs, which keeps running.
pub type Always = Arc<Mutex<HashSet<String>>>;

/// How "always allow" names a harness's tool.
pub fn always_entry(harness: &str, tool: &str) -> String {
    format!("{harness}:{tool}")
}

#[derive(Debug, Clone)]
pub struct Config {
    pub harness: String,
    pub cwd: PathBuf,
    pub policy: Policy,
    /// The session mode in which the harness asks before acting (`harness::Preset::ask_mode`).
    pub ask_mode: Option<String>,
    /// The MCP servers handed to the harness, on top of its own (`mcp::servers`).
    pub mcp: Vec<McpServer>,
    pub always: Always,
    /// The session to pick up again, when the harness stopped mid-conversation: resumed if the
    /// harness can (`session/resume`), else a new one starts.
    pub resume: Option<SessionId>,
    /// The harness must answer `initialize` and `session/new` within this, or the session fails.
    pub start_within: Duration,
    /// A tool call nobody answers is refused after this (ADR-0002: 30 s).
    pub answer_within: Duration,
    /// The session ends after this long with no prompt (ADR-0002: 10 min).
    pub idle: Duration,
}

/// Why a session ended without failing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Idle,
    Reset,
    /// Every sender of inputs is gone: the app is quitting.
    Closed,
}

#[derive(Default)]
struct State {
    phase: Phase,
    transcript: Transcript,
    harness: Option<String>,
    /// The harness the transcript's commands come from, kept after its session ends.
    commands_harness: Option<String>,
    pending: HashMap<u32, oneshot::Sender<bool>>,
    next: u32,
    voice: Voice,
    /// The ACP session running, or the last one: what `Config::resume` takes after a failure.
    session: Option<SessionId>,
}

/// The view's state, shared by the session's tasks; every change is shown.
pub struct Shared {
    state: Mutex<State>,
    sink: Arc<dyn Sink>,
}

impl Shared {
    pub fn new(sink: Arc<dyn Sink>) -> Arc<Self> {
        Arc::new(Self { state: Mutex::default(), sink })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn view(&self) -> View {
        let s = self.lock();
        View {
            phase: s.phase.clone(),
            entries: s.transcript.entries().to_vec(),
            harness: s.harness.clone(),
            voice: s.voice.clone(),
            commands: s.transcript.commands().to_vec(),
            commands_harness: s.commands_harness.clone(),
        }
    }

    /// The session's phase.
    pub fn phase(&self) -> Phase {
        self.lock().phase.clone()
    }

    /// The ACP session running, or the last one to run.
    pub fn session(&self) -> Option<SessionId> {
        self.lock().session.clone()
    }

    /// Sets the talk shortcut's state; shows the view only when it changed (the level moves often).
    pub fn voice(&self, voice: Voice) {
        let changed = {
            let mut s = self.lock();
            let changed = s.voice != voice;
            s.voice = voice;
            changed
        };
        if changed {
            self.sink.show(self.view());
        }
    }

    /// Changes the state, then shows the view.
    pub fn update<T>(&self, change: impl FnOnce(&mut StateRef<'_>) -> T) -> T {
        let out = change(&mut StateRef(&mut self.lock()));
        self.sink.show(self.view());
        out
    }

    /// Answers a waiting tool call; false when none waits under `id`.
    pub fn answer(&self, id: u32, allow: bool) -> bool {
        self.lock().pending.remove(&id).is_some_and(|tx| tx.send(allow).is_ok())
    }

    /// Drops every waiting question: they resolve as cancelled.
    fn drop_questions(&self) {
        self.lock().pending.clear();
    }
}

/// What `Shared::update` lets callers change.
pub struct StateRef<'a>(&'a mut State);

impl StateRef<'_> {
    pub fn phase(&mut self, phase: Phase) {
        // What was heard for a card no longer matters once the card is gone.
        if self.0.phase != phase && matches!(self.0.voice, Voice::Unanswered { .. }) {
            self.0.voice = Voice::Off;
        }
        self.0.phase = phase;
    }

    pub fn harness(&mut self, harness: Option<String>) {
        // The commands listed are one harness's: another one lists its own.
        if let Some(next) = &harness
            && self.0.commands_harness.as_ref() != Some(next)
        {
            self.0.transcript.forget_commands();
            self.0.commands_harness = Some(next.clone());
        }
        self.0.harness = harness;
    }

    /// Forgets the conversation, and the session that held it.
    pub fn clear(&mut self) {
        self.0.transcript.clear();
        self.0.session = None;
    }
}

/// Runs one session on `transport` until it idles, is reset, or fails; `first` is its first prompt.
pub async fn run(
    transport: impl ConnectTo<agent_client_protocol::Client> + 'static,
    config: Config,
    first: Prompt,
    inputs: Inputs,
    shared: Arc<Shared>,
) -> Result<End, agent_client_protocol::Error> {
    let (on_update, on_ask) = (Arc::clone(&shared), Arc::clone(&shared));
    let (policy, always, harness) = (config.policy.clone(), Arc::clone(&config.always), config.harness.clone());
    let answer_within = config.answer_within;
    shared.update(|s| {
        s.phase(Phase::Starting);
        s.harness(Some(config.harness.clone()));
    });
    agent_client_protocol::Client
        .v1()
        .on_receive_notification(
            async move |n: SessionNotification, _cx| {
                let changed = on_update.lock().transcript.apply(&n.update);
                if changed {
                    on_update.sink.show(on_update.view());
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: RequestPermissionRequest, responder, cx| {
                let shared = Arc::clone(&on_ask);
                let (tool, options) = (shared.lock().transcript.learn(&request.tool_call), request.options);
                let gate = policy.gate(tool.kind, &tool.label());
                // Never a send or a delete for good; only a tool the harness names can be remembered.
                let name = tool.name.clone().filter(|_| policy.may_always(tool.kind, &tool.label()));
                let remembered = name.as_ref().is_some_and(|n| crate::common::lock(&always).contains(&always_entry(&harness, n)));
                let Gate::Ask(confirm) = gate else {
                    return responder.respond(RequestPermissionResponse::new(outcome(&options, Some(true))));
                };
                if remembered {
                    return responder.respond(RequestPermissionResponse::new(outcome(&options, Some(true))));
                }
                let (tx, rx) = oneshot::channel();
                let id = shared.update(|s| {
                    s.0.next += 1;
                    let id = s.0.next;
                    s.0.pending.insert(id, tx);
                    let ask = Ask {
                        id,
                        title: tool.title.clone(),
                        name,
                        kind: kind_name(tool.kind),
                        confirm,
                        deadline: now_ms() + answer_within.as_millis() as f64,
                    };
                    s.phase(Phase::Asking { ask });
                    id
                });
                cx.spawn(async move {
                    // Refused when nobody answers in time; cancelled when the prompt is.
                    let answer = match tokio::time::timeout(answer_within, rx).await {
                        Ok(Ok(allow)) => Some(allow),
                        Ok(Err(_)) => None,
                        Err(_) => Some(false),
                    };
                    shared.update(|s| {
                        s.0.pending.remove(&id);
                        if matches!(&s.0.phase, Phase::Asking { ask } if ask.id == id) {
                            s.phase(Phase::Thinking);
                        }
                    });
                    responder.respond(RequestPermissionResponse::new(outcome(&options, answer)))
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(transport, async move |cx: agent_client_protocol::v1::ConnectionTo<Agent>| {
            let start = async {
                let agent = cx.send_request(InitializeRequest::new(ProtocolVersion::V1)).block_task().await?;
                if let Some(why) = mcp::unsupported(&config.mcp, agent.agent_capabilities.mcp_capabilities.http) {
                    return Err(agent_client_protocol::Error::new(agent_client_protocol::ErrorCode::INVALID_PARAMS, why));
                }
                let resumable = agent.agent_capabilities.session_capabilities.resume.is_some();
                if let Some(id) = config.resume.clone().filter(|_| resumable) {
                    let resume = ResumeSessionRequest::new(id.clone(), config.cwd.clone()).mcp_servers(config.mcp.clone());
                    // A session the harness no longer has: a new one, the transcript kept.
                    if let Ok(resumed) = cx.send_request(resume).block_task().await {
                        return Ok((id, resumed.modes));
                    }
                }
                let request = NewSessionRequest::new(config.cwd.clone()).mcp_servers(config.mcp.clone());
                cx.send_request(request).block_task().await.map(|created| (created.session_id, created.modes))
            };
            let (session, modes) = tokio::time::timeout(config.start_within, start).await.map_err(|_| {
                agent_client_protocol::Error::new(
                    agent_client_protocol::ErrorCode::INTERNAL_ERROR,
                    format!("no answer within {} s of starting", config.start_within.as_secs()),
                )
            })??;
            shared.lock().session = Some(session.clone());
            // A harness left in a mode that acts without asking would bypass the policy: refused
            // here, the session fails rather than run unguarded.
            if let Some(mode) = switch_to(modes.as_ref(), config.ask_mode.as_deref()) {
                cx.send_request(SetSessionModeRequest::new(session.clone(), mode)).block_task().await?;
            }
            let mut inputs = inputs.lock().await;
            let mut next = Some(first);
            loop {
                if let Some(asked) = next.take() {
                    prompt(&cx, &session, asked, &mut inputs, &shared).await?;
                }
                shared.update(|s| s.phase(Phase::Idle));
                match tokio::time::timeout(config.idle, inputs.recv()).await {
                    Err(_) => return Ok(End::Idle),
                    Ok(None) => return Ok(End::Closed),
                    Ok(Some(Input::Reset)) => return Ok(End::Reset),
                    Ok(Some(Input::Prompt(asked))) => next = Some(asked),
                    Ok(Some(Input::Cancel | Input::Answer { .. })) => {}
                }
            }
        })
        .await
}

/// Sends one prompt and waits for its end, answering the inputs that arrive meanwhile. A spoken
/// prompt's reply is read aloud once the turn ends, unless it was cancelled.
async fn prompt(
    cx: &agent_client_protocol::v1::ConnectionTo<Agent>,
    session: &SessionId,
    asked: Prompt,
    inputs: &mut mpsc::UnboundedReceiver<Input>,
    shared: &Shared,
) -> Result<(), agent_client_protocol::Error> {
    let from = shared.update(|s| {
        s.0.transcript.user(&asked.text);
        s.phase(Phase::Thinking);
        s.0.transcript.entries().len()
    });
    let request = PromptRequest::new(session.clone(), vec![ContentBlock::Text(TextContent::new(asked.text))]);
    let done = cx.send_request(request).block_task();
    tokio::pin!(done);
    loop {
        tokio::select! {
            result = &mut done => {
                let ended = result?;
                if asked.spoken && ended.stop_reason == StopReason::EndTurn {
                    let said = reply(shared.lock().transcript.entries().get(from..).unwrap_or_default());
                    if let Some(text) = said.as_deref().and_then(voice::readable) {
                        shared.sink.say(&text);
                    }
                }
                return Ok(());
            }
            input = inputs.recv() => match input {
                Some(Input::Answer { id, allow }) => { shared.answer(id, allow); }
                Some(Input::Cancel) | Some(Input::Reset) | None => {
                    shared.drop_questions();
                    cx.send_notification(CancelNotification::new(session.clone()))?;
                }
                // One prompt at a time: the page disables asking while one runs.
                Some(Input::Prompt(_)) => {}
            },
        }
    }
}

/// The reply to read aloud: the turn's last message, its answer after the tool calls.
fn reply(turn: &[Entry]) -> Option<String> {
    turn.iter().rev().find_map(|e| match e {
        Entry::Agent { text } => Some(text.clone()),
        _ => None,
    })
}

/// The option answering `allow` (Some(true) allows once, Some(false) rejects once), or cancelled
/// when the prompt was, or the agent offered no such option.
fn outcome(options: &[PermissionOption], allow: Option<bool>) -> RequestPermissionOutcome {
    let kinds: &[PermissionOptionKind] = match allow {
        Some(true) => &[PermissionOptionKind::AllowOnce, PermissionOptionKind::AllowAlways],
        Some(false) => &[PermissionOptionKind::RejectOnce, PermissionOptionKind::RejectAlways],
        None => &[],
    };
    kinds.iter().find_map(|k| options.iter().find(|o| o.kind == *k)).map_or(RequestPermissionOutcome::Cancelled, |o| {
        RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(o.option_id.clone()))
    })
}

/// The mode to switch to: `ask`, when the harness offers it and is in another one.
fn switch_to(modes: Option<&SessionModeState>, ask: Option<&str>) -> Option<SessionModeId> {
    let (modes, ask) = (modes?, ask?);
    let offered = modes.available_modes.iter().any(|m| &*m.id.0 == ask);
    (offered && &*modes.current_mode_id.0 != ask).then(|| SessionModeId::new(ask))
}

fn kind_name(kind: agent_client_protocol::v1::schema::ToolKind) -> String {
    serde_json::to_value(kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "other".into())
}

fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema::{
        AgentCapabilities, ContentChunk, InitializeResponse, NewSessionResponse, PermissionOptionId, PromptResponse, ResumeSessionResponse,
        SessionCapabilities, SessionMode, SessionResumeCapabilities, SessionUpdate, SetSessionModeResponse, ToolCall, ToolCallUpdate,
        ToolCallUpdateFields, ToolKind,
    };

    use super::super::model::{Confirm, Entry};
    use super::*;

    /// Every view shown, and every reply read aloud.
    #[derive(Default)]
    struct Log(Mutex<Vec<View>>, Mutex<Vec<String>>);

    impl Sink for Log {
        fn show(&self, view: View) {
            self.0.lock().unwrap().push(view);
        }

        fn say(&self, text: &str) {
            self.1.lock().unwrap().push(text.to_owned());
        }
    }

    impl Log {
        fn last(&self) -> View {
            self.0.lock().unwrap().last().cloned().unwrap_or_default()
        }
    }

    type Outcomes = Arc<Mutex<Vec<RequestPermissionOutcome>>>;
    type Modes = Arc<Mutex<Vec<String>>>;

    /// What a harness offers: Claude Code's modes, opening in `auto`.
    fn modes() -> SessionModeState {
        SessionModeState::new("auto", vec![SessionMode::new("default", "Default"), SessionMode::new("auto", "Auto")])
    }

    /// An agent that answers each prompt with "On it.", one tool call of `kind` named `name`
    /// (asking first), and "Done.". It opens sessions in `modes()` and records the modes set.
    fn agent(
        kind: ToolKind,
        name: &'static str,
        outcomes: Outcomes,
        set: Modes,
    ) -> impl ConnectTo<agent_client_protocol::Client> + 'static {
        agent_client_protocol::Agent
            .v1()
            .on_receive_request(
                async |r: InitializeRequest, responder, _cx| responder.respond(InitializeResponse::new(r.protocol_version)),
                agent_client_protocol::on_receive_request!(),
            )
            .on_receive_request(
                async |_: NewSessionRequest, responder, _cx| responder.respond(NewSessionResponse::new("s1").modes(modes())),
                agent_client_protocol::on_receive_request!(),
            )
            .on_receive_request(
                async move |r: SetSessionModeRequest, responder, _cx| {
                    set.lock().unwrap().push(r.mode_id.0.to_string());
                    responder.respond(SetSessionModeResponse::new())
                },
                agent_client_protocol::on_receive_request!(),
            )
            .on_receive_notification(async |_: CancelNotification, _cx| Ok(()), agent_client_protocol::on_receive_notification!())
            .on_receive_request(
                async move |r: PromptRequest, responder, cx| {
                    let (outcomes, session) = (Arc::clone(&outcomes), r.session_id);
                    cx.spawn({
                        let cx = cx.clone();
                        async move {
                            let say = |update| cx.send_notification(SessionNotification::new(session.clone(), update));
                            say(SessionUpdate::AgentMessageChunk(ContentChunk::new(ContentBlock::Text(TextContent::new("On it.")))))?;
                            say(SessionUpdate::ToolCall(ToolCall::new("t1", name).kind(kind).name(name.to_owned())))?;
                            let options = vec![
                                PermissionOption::new(PermissionOptionId::new("yes"), "Allow", PermissionOptionKind::AllowOnce),
                                PermissionOption::new(PermissionOptionId::new("no"), "Reject", PermissionOptionKind::RejectOnce),
                            ];
                            let asked = RequestPermissionRequest::new(
                                session.clone(),
                                ToolCallUpdate::new("t1", ToolCallUpdateFields::new()),
                                options,
                            );
                            let answer = cx.send_request(asked).block_task().await?;
                            let cancelled = answer.outcome == RequestPermissionOutcome::Cancelled;
                            outcomes.lock().unwrap().push(answer.outcome);
                            say(SessionUpdate::AgentMessageChunk(ContentChunk::new(ContentBlock::Text(TextContent::new("Done.")))))?;
                            responder.respond(PromptResponse::new(if cancelled { StopReason::Cancelled } else { StopReason::EndTurn }))
                        }
                    })
                },
                agent_client_protocol::on_receive_request!(),
            )
    }

    fn config(answer_within: Duration, idle: Duration) -> Config {
        Config {
            harness: "fake".into(),
            cwd: std::env::temp_dir(),
            policy: Policy::default(),
            ask_mode: Some("default".into()),
            mcp: Vec::new(),
            always: Always::default(),
            resume: None,
            start_within: Duration::from_secs(5),
            answer_within,
            idle,
        }
    }

    struct Rig {
        tx: mpsc::UnboundedSender<Input>,
        log: Arc<Log>,
        outcomes: Outcomes,
        modes: Modes,
        run: tokio::task::JoinHandle<Result<End, agent_client_protocol::Error>>,
    }

    fn start(kind: ToolKind, name: &'static str, config: Config) -> Rig {
        start_with("add lunch".into(), kind, name, config)
    }

    fn start_with(first: Prompt, kind: ToolKind, name: &'static str, config: Config) -> Rig {
        let (tx, rx) = mpsc::unbounded_channel();
        let (log, outcomes, modes) = (Arc::new(Log::default()), Outcomes::default(), Modes::default());
        let shared = Shared::new(Arc::clone(&log) as Arc<dyn Sink>);
        let agent = agent(kind, name, Arc::clone(&outcomes), Arc::clone(&modes));
        let run = tokio::spawn(run(agent, config, first, Arc::new(AsyncMutex::new(rx)), shared));
        Rig { tx, log, outcomes, modes, run }
    }

    /// An agent that can resume sessions (when `resumable`), records how each session started
    /// (`new`, `resume <id>`) and answers each prompt with "Back.". Resuming fails when `lost`.
    fn resumer(resumable: bool, lost: bool, started: Modes) -> impl ConnectTo<agent_client_protocol::Client> + 'static {
        let (on_new, on_resume) = (Arc::clone(&started), started);
        let caps = AgentCapabilities::new()
            .session_capabilities(SessionCapabilities::new().resume(resumable.then(SessionResumeCapabilities::new)));
        agent_client_protocol::Agent
            .v1()
            .on_receive_request(
                async move |r: InitializeRequest, responder, _cx| {
                    responder.respond(InitializeResponse::new(r.protocol_version).agent_capabilities(caps.clone()))
                },
                agent_client_protocol::on_receive_request!(),
            )
            .on_receive_request(
                async move |_: NewSessionRequest, responder, _cx| {
                    on_new.lock().unwrap().push("new".into());
                    responder.respond(NewSessionResponse::new("s2"))
                },
                agent_client_protocol::on_receive_request!(),
            )
            .on_receive_request(
                async move |r: ResumeSessionRequest, responder, _cx| {
                    on_resume.lock().unwrap().push(format!("resume {}", r.session_id.0));
                    if lost {
                        return responder.respond_with_error(agent_client_protocol::Error::new(
                            agent_client_protocol::ErrorCode::INVALID_PARAMS,
                            "no such session",
                        ));
                    }
                    responder.respond(ResumeSessionResponse::new().modes(modes()))
                },
                agent_client_protocol::on_receive_request!(),
            )
            .on_receive_request(
                async |_: SetSessionModeRequest, responder, _cx| responder.respond(SetSessionModeResponse::new()),
                agent_client_protocol::on_receive_request!(),
            )
            .on_receive_request(
                async |r: PromptRequest, responder, cx| {
                    let chunk = ContentChunk::new(ContentBlock::Text(TextContent::new("Back.")));
                    cx.send_notification(SessionNotification::new(r.session_id, SessionUpdate::AgentMessageChunk(chunk)))?;
                    responder.respond(PromptResponse::new(StopReason::EndTurn))
                },
                agent_client_protocol::on_receive_request!(),
            )
    }

    async fn resumed(resumable: bool, lost: bool) -> (Vec<String>, Option<SessionId>) {
        let started = Modes::default();
        let (_tx, rx) = mpsc::unbounded_channel();
        let config = Config { resume: Some(SessionId::new("s1")), ..config(Duration::from_secs(5), Duration::from_millis(50)) };
        let shared = Shared::new(Arc::new(Log::default()));
        let agent = resumer(resumable, lost, Arc::clone(&started));
        assert_eq!(run(agent, config, "and move it".into(), Arc::new(AsyncMutex::new(rx)), Arc::clone(&shared)).await.unwrap(), End::Idle);
        let seen = started.lock().unwrap().clone();
        (seen, shared.session())
    }

    async fn until(log: &Log, what: impl Fn(&View) -> bool) -> View {
        for _ in 0..400 {
            let view = log.last();
            if what(&view) {
                return view;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("never reached; last view: {:?}", log.last());
    }

    fn selected(id: &str) -> RequestPermissionOutcome {
        RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(PermissionOptionId::new(id)))
    }

    fn asking(view: &View) -> Option<Ask> {
        match &view.phase {
            Phase::Asking { ask } => Some(ask.clone()),
            _ => None,
        }
    }

    #[tokio::test]
    async fn reads_run_without_asking_and_the_answer_streams_in() {
        let rig = start(ToolKind::Read, "list_events", config(Duration::from_secs(5), Duration::from_millis(100)));
        let end = rig.run.await.unwrap().unwrap();
        assert_eq!(end, End::Idle);
        assert_eq!(*rig.outcomes.lock().unwrap(), [selected("yes")]);
        assert_eq!(*rig.modes.lock().unwrap(), ["default"], "switched out of auto before the prompt");
        let view = rig.log.last();
        assert_eq!(view.harness.as_deref(), Some("fake"));
        assert_eq!(view.entries[0], Entry::User { text: "add lunch".into() });
        assert_eq!(view.entries.last(), Some(&Entry::Agent { text: "Done.".into() }));
        assert!(rig.log.0.lock().unwrap().iter().all(|v| asking(v).is_none()));
    }

    #[tokio::test]
    async fn changes_wait_for_a_yes() {
        let rig = start(ToolKind::Edit, "create_event", config(Duration::from_secs(5), Duration::from_secs(5)));
        let ask = asking(&until(&rig.log, |v| asking(v).is_some()).await).unwrap();
        assert_eq!((ask.title.as_str(), ask.kind.as_str(), ask.confirm), ("create_event", "edit", Confirm::VoiceOrClick));
        rig.tx.send(Input::Answer { id: ask.id, allow: true }).unwrap();
        until(&rig.log, |v| v.phase == Phase::Idle).await;
        assert_eq!(*rig.outcomes.lock().unwrap(), [selected("yes")]);
        rig.tx.send(Input::Reset).unwrap();
        assert_eq!(rig.run.await.unwrap().unwrap(), End::Reset);
    }

    #[tokio::test]
    async fn a_no_rejects_and_sending_takes_a_click() {
        let rig = start(ToolKind::Edit, "gmail_send_message", config(Duration::from_secs(5), Duration::from_secs(5)));
        let ask = asking(&until(&rig.log, |v| asking(v).is_some()).await).unwrap();
        assert_eq!(ask.confirm, Confirm::Click);
        rig.tx.send(Input::Answer { id: ask.id, allow: false }).unwrap();
        until(&rig.log, |v| v.phase == Phase::Idle).await;
        assert_eq!(*rig.outcomes.lock().unwrap(), [selected("no")]);
        drop(rig.tx);
        assert_eq!(rig.run.await.unwrap().unwrap(), End::Closed);
    }

    #[tokio::test]
    async fn nobody_answering_refuses() {
        let rig = start(ToolKind::Delete, "delete_event", config(Duration::from_millis(30), Duration::from_millis(200)));
        assert_eq!(rig.run.await.unwrap().unwrap(), End::Idle);
        assert_eq!(*rig.outcomes.lock().unwrap(), [selected("no")]);
    }

    #[tokio::test]
    async fn cancelling_drops_the_question() {
        let rig = start(ToolKind::Other, "create_event", config(Duration::from_secs(5), Duration::from_millis(200)));
        until(&rig.log, |v| asking(v).is_some()).await;
        rig.tx.send(Input::Cancel).unwrap();
        assert_eq!(rig.run.await.unwrap().unwrap(), End::Idle);
        assert_eq!(*rig.outcomes.lock().unwrap(), [RequestPermissionOutcome::Cancelled]);
    }

    #[tokio::test]
    async fn a_spoken_prompt_has_its_reply_read_aloud() {
        let config = || config(Duration::from_secs(5), Duration::from_millis(100));
        let rig = start_with(Prompt::spoken("ajoute un déjeuner"), ToolKind::Read, "list_events", config());
        assert_eq!(rig.run.await.unwrap().unwrap(), End::Idle);
        assert_eq!(*rig.log.1.lock().unwrap(), ["Done."], "the turn's last message, not \"On it.\"");

        let rig = start(ToolKind::Read, "list_events", config());
        assert_eq!(rig.run.await.unwrap().unwrap(), End::Idle);
        assert!(rig.log.1.lock().unwrap().is_empty(), "a typed prompt's reply is only shown");

        let rig = start_with(Prompt::spoken("ajoute"), ToolKind::Edit, "create_event", config());
        until(&rig.log, |v| asking(v).is_some()).await;
        rig.tx.send(Input::Cancel).unwrap();
        assert_eq!(rig.run.await.unwrap().unwrap(), End::Idle);
        assert!(rig.log.1.lock().unwrap().is_empty(), "a cancelled turn isn't read");
    }

    #[test]
    fn reads_the_turns_last_message() {
        let turn = [Entry::Agent { text: "On it.".into() }, Entry::User { text: "x".into() }, Entry::Agent { text: "Done.".into() }];
        assert_eq!(reply(&turn).as_deref(), Some("Done."));
        assert_eq!(reply(&[]), None);
        assert_eq!(Prompt::from("hi".to_owned()), Prompt { text: "hi".into(), spoken: false });
    }

    #[tokio::test]
    async fn a_failed_session_is_picked_up_again_when_the_harness_can() {
        assert_eq!(resumed(true, false).await, (vec!["resume s1".into()], Some(SessionId::new("s1"))));
        assert_eq!(resumed(false, false).await, (vec!["new".into()], Some(SessionId::new("s2"))), "it can't: a new session");
        assert_eq!(resumed(true, true).await, (vec!["resume s1".into(), "new".into()], Some(SessionId::new("s2"))), "it lost it");
    }

    #[test]
    fn clearing_forgets_the_session() {
        let shared = Shared::new(Arc::new(Log::default()));
        shared.lock().session = Some(SessionId::new("s1"));
        shared.update(|s| s.clear());
        assert_eq!(shared.session(), None);
    }

    #[tokio::test]
    async fn a_harness_that_never_answers_fails_instead_of_starting_forever() {
        let silent = agent_client_protocol::Agent.v1().on_receive_request(
            async |_: InitializeRequest, _responder, _cx| std::future::pending::<Result<(), agent_client_protocol::Error>>().await,
            agent_client_protocol::on_receive_request!(),
        );
        let (_tx, rx) = mpsc::unbounded_channel();
        let config = Config { start_within: Duration::from_millis(50), ..config(Duration::from_secs(5), Duration::from_secs(5)) };
        let shared = Shared::new(Arc::new(Log::default()));
        let error = run(silent, config, "hi".into(), Arc::new(AsyncMutex::new(rx)), shared).await.unwrap_err();
        assert!(error.message.contains("no answer within"), "{error:?}");
    }

    #[tokio::test]
    async fn a_tool_allowed_for_good_runs_without_asking_but_a_send_still_asks() {
        let mut remembered = config(Duration::from_secs(5), Duration::from_millis(100));
        remembered.always = Arc::new(Mutex::new(HashSet::from([always_entry("fake", "create_event")])));
        let rig = start(ToolKind::Edit, "create_event", remembered.clone());
        assert_eq!(rig.run.await.unwrap().unwrap(), End::Idle);
        assert_eq!(*rig.outcomes.lock().unwrap(), [selected("yes")]);
        assert!(rig.log.0.lock().unwrap().iter().all(|v| asking(v).is_none()));

        remembered.always = Arc::new(Mutex::new(HashSet::from([always_entry("fake", "send_message")])));
        let rig = start(ToolKind::Edit, "send_message", remembered);
        let ask = asking(&until(&rig.log, |v| asking(v).is_some()).await).unwrap();
        assert_eq!((ask.confirm, ask.name), (Confirm::Click, None), "a send is never offered, nor taken, for good");
    }

    #[tokio::test]
    async fn the_changes_card_names_its_tool_so_it_can_be_allowed_for_good() {
        let rig = start(ToolKind::Edit, "create_event", config(Duration::from_secs(5), Duration::from_secs(5)));
        let ask = asking(&until(&rig.log, |v| asking(v).is_some()).await).unwrap();
        assert_eq!(ask.name.as_deref(), Some("create_event"));
    }

    #[tokio::test]
    async fn an_mcp_server_by_url_needs_a_harness_that_reaches_one() {
        let mut config = config(Duration::from_secs(5), Duration::from_secs(5));
        config.mcp = vec![McpServer::Http(agent_client_protocol::v1::schema::McpServerHttp::new("notes", "https://example.com/mcp"))];
        let (_tx, rx) = mpsc::unbounded_channel();
        let agent = agent(ToolKind::Read, "x", Outcomes::default(), Modes::default());
        let error =
            run(agent, config, "hi".into(), Arc::new(AsyncMutex::new(rx)), Shared::new(Arc::new(Log::default()))).await.unwrap_err();
        assert!(error.message.contains("“notes”"), "{error:?}");
    }

    #[test]
    fn shows_the_voice_only_when_it_changes_and_forgets_an_unanswered_card() {
        let log = Arc::new(Log::default());
        let shared = Shared::new(Arc::clone(&log) as Arc<dyn Sink>);
        shared.voice(Voice::Listening { level: 0.5 });
        shared.voice(Voice::Listening { level: 0.5 });
        assert_eq!(log.0.lock().unwrap().len(), 1, "the same level isn't shown twice");
        shared.voice(Voice::Unanswered { heard: "peut-être".into() });
        shared.update(|s| s.phase(Phase::Idle));
        assert_eq!(log.last().voice, Voice::Unanswered { heard: "peut-être".into() }, "same phase: still shown");
        shared.update(|s| s.phase(Phase::Thinking));
        assert_eq!((log.last().voice, shared.phase()), (Voice::Off, Phase::Thinking));
        shared.voice(Voice::NeedsModel);
        shared.update(|s| s.phase(Phase::Idle));
        assert_eq!(log.last().voice, Voice::NeedsModel, "only what was heard for a card goes");
    }

    #[test]
    fn switches_to_the_asking_mode_only_when_offered_and_not_in_it() {
        let auto = modes();
        assert_eq!(switch_to(Some(&auto), Some("default")), Some(SessionModeId::new("default")));
        assert_eq!(switch_to(Some(&auto), Some("auto")), None);
        assert_eq!(switch_to(Some(&auto), Some("plan")), None);
        assert_eq!(switch_to(Some(&auto), None), None);
        assert_eq!(switch_to(None, Some("default")), None);
    }

    #[test]
    fn answers_with_the_options_the_agent_offered() {
        let always = [PermissionOption::new(PermissionOptionId::new("a"), "Always", PermissionOptionKind::AllowAlways)];
        assert_eq!(outcome(&always, Some(true)), selected("a"));
        assert_eq!(outcome(&always, Some(false)), RequestPermissionOutcome::Cancelled);
        assert_eq!(outcome(&always, None), RequestPermissionOutcome::Cancelled);
        assert_eq!(kind_name(ToolKind::SwitchMode), "switch_mode");
    }
}
