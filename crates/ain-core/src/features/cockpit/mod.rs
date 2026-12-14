//! Cockpit: ask an agent harness the user already runs (Claude Code, Codex, OpenCode, Gemini CLI)
//! to do things, over the Agent Client Protocol (ADR-0002). AiN starts the harness in ACP mode,
//! opens a session in its own folder, streams the conversation to the island and answers the
//! harness's permission requests: reading runs alone, changes wait for the user's yes (`policy`).
//!
//! One task owns the harness, on a thread of its own: it waits for a prompt, starts the harness
//! and its session (`session::run`), and starts over once the session idles (10 minutes), is
//! reset, or fails. Prompts are typed in the popup, or spoken while holding the talk shortcut
//! (`listen`), which also answers a card with a spoken yes or no (`voice`).

pub mod discover;
mod harness;
mod listen;
#[cfg(test)]
mod live;
mod mcp;
mod model;
mod policy;
mod session;
mod transcript;
mod voice;

use std::{
    collections::HashSet,
    ffi::OsString,
    path::PathBuf,
    sync::{Arc, atomic::AtomicU64},
    time::Duration,
};

use agent_client_protocol::{AcpAgent, AcpAgentConfig};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{Mutex as AsyncMutex, mpsc};

pub use self::{
    harness::Harness,
    listen::Command,
    mcp::{secret_key, valid_name, valid_var},
    model::{Ask, Confirm, Entry, Phase, Slash, SlashKind, Step, ToolStatus, View, Voice},
    policy::KEYWORDS,
};
use self::{
    policy::Policy,
    session::{Always, Config, End, Input, Inputs, Shared, Sink},
};
use crate::{
    Core, Event, Res,
    common::worker::Worker,
    features::tts::Tts,
    popup, secrets,
    settings::{self, SettingsChanged},
};

const FEATURE: &str = "cockpit";
/// The command whose shortcut is held to talk to the cockpit.
const TALK: &str = "cockpit.talk";
/// How often the microphone's audio moves along while listening.
const TICK: Duration = Duration::from_millis(50);
/// A harness that hasn't opened its session by then has failed (a cold Claude Code takes ~10 s).
const START_WITHIN: Duration = Duration::from_secs(60);
/// A tool call nobody answers is refused after this (ADR-0002 §4).
const ANSWER_WITHIN: Duration = Duration::from_secs(30);
/// The session starts afresh after this long with no prompt (ADR-0002 §5).
const IDLE: Duration = Duration::from_secs(10 * 60);

/// The whole view, sent on every change.
#[derive(Debug, Clone, Serialize)]
pub struct ViewChanged(pub View);
impl Event for ViewChanged {}

struct Emit(Core);

impl Sink for Emit {
    fn show(&self, view: View) {
        ViewChanged(view).emit(&self.0);
    }

    fn say(&self, text: &str) {
        if speaks_replies(&settings::current(&self.0))
            && let Some(tts) = self.0.try_state::<Tts>()
            && let Err(e) = tts.say(text)
        {
            eprintln!("island: cockpit: can't read the reply: {e}");
        }
    }
}

/// Stops a reply being read: the user talks or types.
fn hush(core: &Core) {
    if let Some(tts) = core.try_state::<Tts>() {
        let _ = tts.hush();
    }
}

/// Whether a spoken prompt's reply is read aloud (Settings → Cockpit); on unless turned off.
fn speaks_replies(settings: &Value) -> bool {
    settings::option(settings, FEATURE, "speakReplies").and_then(Value::as_bool).unwrap_or(true)
}

/// The conversation with an agent harness. `ViewChanged` follows it.
pub struct Cockpit {
    core: Core,
    shared: Arc<Shared>,
    inputs: mpsc::UnboundedSender<Input>,
    talk: Worker<listen::Command>,
    always: Always,
}

impl Cockpit {
    fn send(&self, input: Input) -> Res<()> {
        self.inputs.send(input).map_err(|_| crate::Error::WorkerGone)
    }

    pub fn state(&self) -> View {
        self.shared.view()
    }

    /// Asks the harness to do something; starts it, and its session, when none runs.
    pub fn ask(&self, text: &str) -> Res<()> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        // A typed instruction interrupts a reply being read.
        hush(&self.core);
        self.send(Input::Prompt(text.into()))
    }

    /// Stops the running prompt.
    pub fn cancel(&self) -> Res<()> {
        self.send(Input::Cancel)
    }

    /// Answers the tool call waiting under `id`.
    pub fn answer(&self, id: u32, allow: bool) -> Res<()> {
        self.send(Input::Answer { id, allow })
    }

    /// Starts or stops listening, as the talk shortcut does (the tab's microphone button taps it).
    pub fn talk(&self, command: listen::Command) -> Res<()> {
        self.talk.send(command)
    }

    /// Allows the tool call waiting under `id`, and from now on every call of that tool by this
    /// harness: Settings lists it under "Always allowed", where removing it asks again.
    pub fn always(&self, id: u32) -> Res<()> {
        let view = self.shared.view();
        let (Phase::Asking { ask }, Some(harness)) = (&view.phase, &view.harness) else { return Ok(()) };
        let Some(name) = ask.name.as_ref().filter(|_| ask.id == id) else { return Ok(()) };
        let entry = session::always_entry(harness, name);
        crate::common::lock(&self.always).insert(entry.clone());
        settings::update(&self.core, |value| remember(value, &entry))?;
        self.send(Input::Answer { id, allow: true })
    }

    /// What the harness in use has on this computer, read from its own files (`discover`): the one
    /// running, else the one the next prompt starts. It reads folders and settings, so call it off
    /// the main thread; each call reads afresh, which is how a skill installed meanwhile shows.
    pub fn discover(&self) -> discover::Discovery {
        let id = self.shared.view().harness.unwrap_or_else(|| {
            let options = Options::read(&settings::current(&self.core));
            harness::chosen(options.harness.as_deref(), &detect()).id.to_owned()
        });
        discover::discover(&id, &discover::Env::system())
    }

    /// Forgets the conversation and stops the harness.
    pub fn reset(&self) -> Res<()> {
        self.send(Input::Reset)
    }

    /// Saves an MCP server's secret in the credential store; an empty value removes it. The store
    /// can wait on the system: call it off the main thread.
    pub fn set_mcp_secret(&self, key: &str, value: &str) -> Res<()> {
        mcp_keys(std::slice::from_ref(&key))?;
        secrets::set(&self.core, FEATURE, key, value)
    }
}

/// Every harness AiN can drive, and whether it is installed.
pub fn harnesses() -> Vec<Harness> {
    detect()
}

/// Which of the MCP servers' secrets are saved, without reading them out. The store can wait on
/// the system: call it off the main thread.
pub fn mcp_secrets(keys: &[String]) -> Res<Vec<bool>> {
    mcp_keys(keys)?;
    secrets::saved_keys(FEATURE, keys)
}

/// The cockpit's commands only reach its MCP servers' secrets (`mcp::secret_key`).
fn mcp_keys<K: AsRef<str>>(keys: &[K]) -> Res<()> {
    match keys.iter().map(AsRef::as_ref).find(|k| !k.starts_with("mcp-")) {
        Some(key) => Err(crate::Error::msg(format!("not an MCP server's secret: {key:?}"))),
        None => Ok(()),
    }
}

/// Adds `entry` to the saved "always allowed" tools, once.
fn remember(settings: &mut Value, entry: &str) {
    fn object(value: &mut Value) -> &mut serde_json::Map<String, Value> {
        if !value.is_object() {
            *value = Value::Object(serde_json::Map::new());
        }
        match value {
            Value::Object(map) => map,
            _ => unreachable!("just made an object"),
        }
    }
    let options = object(object(settings).entry("options").or_insert(Value::Null));
    let list = object(options.entry(FEATURE).or_insert(Value::Null)).entry("always").or_insert(Value::Null);
    if !list.is_array() {
        *list = Value::Array(Vec::new());
    }
    if let Value::Array(items) = list
        && !items.iter().any(|v| v == entry)
    {
        items.push(entry.into());
    }
}

/// The tools allowed for good, as Settings lists them.
fn always_allowed(settings: &Value) -> HashSet<String> {
    let list = settings::option(settings, FEATURE, "always").and_then(Value::as_array);
    list.into_iter().flatten().filter_map(Value::as_str).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()
}

fn detect() -> Vec<Harness> {
    let exts = harness::executable_extensions();
    let exts: Vec<&str> = exts.iter().map(String::as_str).collect();
    harness::detect(std::env::var_os("PATH").as_deref(), &exts)
}

/// The cockpit's options, as Settings saved them.
#[derive(Debug, Clone, PartialEq)]
struct Options {
    harness: Option<String>,
    folder: Option<PathBuf>,
    policy: Policy,
    /// The MCP server list, as saved (`mcp::read`).
    mcp: String,
}

impl Options {
    fn read(settings: &Value) -> Self {
        let text =
            |key| settings::option(settings, FEATURE, key).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(str::to_owned);
        let auto_read = settings::option(settings, FEATURE, "autoRead").and_then(Value::as_bool).unwrap_or(true);
        let policy = match settings::option(settings, FEATURE, "keywords").and_then(Value::as_array) {
            Some(words) => Policy::new(auto_read, words.iter().filter_map(Value::as_str)),
            None => Policy { auto_read, ..Policy::default() },
        };
        Self { harness: text("harness"), folder: text("folder").map(PathBuf::from), policy, mcp: text("mcp").unwrap_or_default() }
    }

    /// Where the harness works: the folder chosen, else `~/AiN/cockpit` (ADR-0002 §1).
    fn folder(&self) -> PathBuf {
        self.folder.clone().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("AiN").join("cockpit"))
    }
}

/// Waits for a prompt, then runs a session for it; again until the app quits.
async fn drive(core: Core, shared: Arc<Shared>, inputs: Inputs, always: Always) {
    // The session a failed harness held: the next prompt picks it up again (ADR-0002 §5).
    let mut resume = None;
    loop {
        let first = loop {
            match inputs.lock().await.recv().await {
                None => return,
                Some(Input::Prompt(asked)) => break asked,
                Some(Input::Reset) => {
                    resume = None;
                    shared.update(|s| {
                        s.clear();
                        s.phase(Phase::Idle);
                        s.harness(None);
                    });
                }
                Some(Input::Cancel | Input::Answer { .. }) => {}
            }
        };
        let options = Options::read(&settings::current(&core));
        let found = detect();
        let preset = harness::chosen(options.harness.as_deref(), &found);
        let exts = harness::executable_extensions();
        let exts: Vec<&str> = exts.iter().map(String::as_str).collect();
        let path: Option<OsString> = std::env::var_os("PATH");
        let Some(program) = harness::find(preset.program, path.as_deref(), &exts) else {
            shared.update(|s| s.phase(Phase::Missing { harness: preset.label.into(), install: preset.install.into() }));
            continue;
        };
        let cwd = options.folder();
        if let Err(e) = std::fs::create_dir_all(&cwd) {
            shared.update(|s| s.phase(Phase::Failed { message: format!("Can't create {}: {e}", cwd.display()) }));
            continue;
        }
        let mcp = match servers(&options.mcp) {
            Ok(servers) => servers,
            Err(message) => {
                shared.update(|s| s.phase(Phase::Failed { message }));
                continue;
            }
        };
        let agent = AcpAgent::new(AcpAgentConfig::new(program).args(preset.args.iter().copied()).envs(preset.env.iter().copied()));
        let config = Config {
            harness: preset.id.into(),
            cwd,
            policy: options.policy,
            ask_mode: preset.ask_mode.map(str::to_owned),
            mcp,
            always: Arc::clone(&always),
            resume: resume.take(),
            start_within: START_WITHIN,
            answer_within: ANSWER_WITHIN,
            idle: IDLE,
        };
        match session::run(agent, config, first, Arc::clone(&inputs), Arc::clone(&shared)).await {
            Ok(End::Closed) => return,
            Ok(End::Idle | End::Reset) => shared.update(|s| {
                s.clear();
                s.phase(Phase::Idle);
                s.harness(None);
            }),
            Err(e) => {
                resume = shared.session();
                shared.update(|s| {
                    s.phase(Phase::Failed { message: format!("{} stopped: {e}", preset.label) });
                    s.harness(None);
                });
            }
        }
    }
}

/// The MCP servers saved in `raw`, their secrets read from the credential store. That may wait on
/// a system prompt, which this thread can afford: no session runs yet.
fn servers(raw: &str) -> Result<Vec<agent_client_protocol::v1::schema::McpServer>, String> {
    let specs = mcp::read(raw)?;
    mcp::servers(&specs, &|key| secrets::get(FEATURE, key).map_err(|e| e.to_string()))
}

/// Runs `drive` for the life of the app, on a thread and a runtime of its own.
fn spawn(core: Core, shared: Arc<Shared>, inputs: mpsc::UnboundedReceiver<Input>, always: Always) -> std::io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build()?;
    std::thread::Builder::new()
        .name("cockpit".into())
        .spawn(move || runtime.block_on(drive(core, shared, Arc::new(AsyncMutex::new(inputs)), always)))?;
    Ok(())
}

pub fn init(core: &Core) -> std::io::Result<Arc<Cockpit>> {
    let shared = Shared::new(Arc::new(Emit(core.clone())));
    let (tx, rx) = mpsc::unbounded_channel();
    let talk =
        listen::Talk { core: core.clone(), shared: Arc::clone(&shared), inputs: tx.clone(), generation: Arc::new(AtomicU64::new(0)) };
    let worker = crate::common::worker::spawn("cockpit-talk", TICK, listen::Mic::default, move |mic, command| mic.step(&talk, command))?;
    let always: Always = Arc::new(std::sync::Mutex::new(always_allowed(&settings::current(core))));
    let cockpit =
        core.manage(Cockpit { core: core.clone(), shared: Arc::clone(&shared), inputs: tx, talk: worker, always: Arc::clone(&always) });
    let heard = Arc::clone(&cockpit);
    popup::Action::listen_any(core, move |action| {
        if action.command == TALK
            && let Err(e) = heard.talk.send(listen::command_for(action.kind))
        {
            eprintln!("island: cockpit: {e}");
        }
    });
    spawn(core.clone(), shared, rx, Arc::clone(&always))?;
    // Another harness, folder, policy or MCP list: the next prompt starts a fresh session with
    // it. The tools always allowed change in place: answering "Always" mustn't end the session.
    let (followed, last) = (Arc::clone(&cockpit), std::sync::Mutex::new(Options::read(&settings::current(core))));
    SettingsChanged::listen_any(core, move |event| {
        *crate::common::lock(&always) = always_allowed(&event.0);
        let next = Options::read(&event.0);
        let mut last = crate::common::lock(&last);
        if *last != next {
            *last = next;
            let _ = followed.send(Input::Reset);
        }
    });
    Ok(cockpit)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_its_options() {
        let settings =
            json!({ "options": { "cockpit": { "harness": "codex", "folder": " ", "autoRead": false, "keywords": ["Archive"] } } });
        let options = Options::read(&settings);
        assert_eq!(options.harness.as_deref(), Some("codex"));
        assert_eq!(options.folder, None);
        assert_eq!(options.policy, Policy::new(false, ["archive"]));
        assert!(options.folder().ends_with("AiN/cockpit"));
    }

    #[test]
    fn remembers_a_tool_once_whatever_the_file_held() {
        let mut settings = Value::Null;
        remember(&mut settings, "claude:Write");
        remember(&mut settings, "claude:Write");
        assert_eq!(settings, json!({ "options": { "cockpit": { "always": ["claude:Write"] } } }));
        remember(&mut settings, "opencode:edit");
        assert_eq!(always_allowed(&settings), HashSet::from(["claude:Write".to_owned(), "opencode:edit".to_owned()]));
        let mut odd = json!({ "options": { "cockpit": { "harness": "claude", "always": "x" } }, "theme": "dark" });
        remember(&mut odd, "claude:Bash");
        assert_eq!(odd, json!({ "options": { "cockpit": { "harness": "claude", "always": ["claude:Bash"] } }, "theme": "dark" }));
        assert!(always_allowed(&json!({ "options": { "cockpit": { "always": [" ", 3] } } })).is_empty());
    }

    #[test]
    fn reads_replies_aloud_unless_turned_off() {
        assert!(speaks_replies(&Value::Null));
        assert!(!speaks_replies(&json!({ "options": { "cockpit": { "speakReplies": false } } })));
    }

    #[test]
    fn reaches_only_mcp_secrets() {
        assert!(mcp_keys(&["mcp-calendar-TOKEN"]).is_ok());
        assert!(mcp_keys(&["mcp-a-B".to_owned(), "openai".to_owned()]).is_err());
        assert!(mcp_secrets(&["openai".into()]).is_err(), "refused before the credential store is asked");
    }

    #[test]
    fn defaults_without_settings() {
        let options = Options::read(&Value::Null);
        assert_eq!((options.harness, options.policy), (None, Policy::default()));
    }

    #[test]
    fn views_serialize_for_the_page() {
        let json =
            serde_json::to_value(View { phase: Phase::Missing { harness: "Codex".into(), install: "npm i".into() }, ..View::default() })
                .unwrap();
        assert_eq!(
            json,
            json!({
                "phase": { "phase": "missing", "harness": "Codex", "install": "npm i" },
                "entries": [],
                "harness": null,
                "voice": { "state": "off" },
                "commands": [],
                "commandsHarness": null
            })
        );
    }

    /// With no session, only a prompt starts one: a reset shows the idle view, the rest is dropped.
    #[tokio::test]
    async fn a_reset_before_any_prompt_shows_an_idle_view() {
        #[derive(Default)]
        struct Log(std::sync::Mutex<Vec<View>>);
        impl Sink for Log {
            fn show(&self, view: View) {
                self.0.lock().unwrap().push(view);
            }
        }
        let log = Arc::new(Log::default());
        let shared = Shared::new(Arc::clone(&log) as Arc<dyn Sink>);
        let (tx, rx) = mpsc::unbounded_channel();
        let core = Core::new(crate::Paths::under(&std::env::temp_dir().join(format!("ain-cockpit-drive-{}", std::process::id()))));
        tx.send(Input::Cancel).unwrap();
        tx.send(Input::Reset).unwrap();
        drop(tx);
        drive(core, shared, Arc::new(AsyncMutex::new(rx)), Always::default()).await;
        assert_eq!(*log.0.lock().unwrap(), [View::default()]);
    }
}
