//! Cockpit: ask an agent harness the user already runs (Claude Code, Codex, OpenCode, Gemini CLI)
//! to do things, over the Agent Client Protocol (ADR-0002). AiN starts the harness in ACP mode,
//! opens a session in its own folder, streams the conversation to the island and answers the
//! harness's permission requests: reading runs alone, changes wait for the user's yes (`policy`).
//!
//! One task owns the harness: it waits for a prompt, starts the harness and its session
//! (`session::run`), and starts over once the session idles (10 minutes), is reset, or fails.
//! Prompts are typed in the popup, or spoken while holding the talk shortcut (`listen`), which
//! also answers a card with a spoken yes or no (`voice`).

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
use specta::Type;
use tauri::{AppHandle, Manager, State, Wry, plugin::TauriPlugin};
use tauri_specta::Event;
use tokio::sync::{Mutex as AsyncMutex, mpsc};

use self::{
    harness::Harness,
    model::{Phase, View},
    policy::Policy,
    session::{Always, Config, End, Input, Inputs, Shared, Sink},
};
use crate::{
    Res,
    common::worker::Worker,
    shell::{
        popup, secrets,
        settings::{self, SettingsChanged},
    },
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
#[derive(Debug, Clone, Serialize, Type, Event)]
pub struct ViewChanged(pub View);

struct Emit(AppHandle);

impl Sink for Emit {
    fn show(&self, view: View) {
        let _ = ViewChanged(view).emit(&self.0);
    }

    fn say(&self, text: &str) {
        if speaks_replies(&settings::current(&self.0))
            && let Err(e) = crate::features::tts::say(&self.0, text)
        {
            eprintln!("island: cockpit: can't read the reply: {e}");
        }
    }
}

/// Whether a spoken prompt's reply is read aloud (Settings → Cockpit); on unless turned off.
fn speaks_replies(settings: &Value) -> bool {
    settings::option(settings, FEATURE, "speakReplies").and_then(Value::as_bool).unwrap_or(true)
}

struct Cockpit {
    shared: Arc<Shared>,
    inputs: mpsc::UnboundedSender<Input>,
    talk: Worker<listen::Command>,
    always: Always,
}

impl Cockpit {
    fn send(&self, input: Input) -> Res<()> {
        self.inputs.send(input).map_err(|_| crate::Error::WorkerGone)
    }
}

#[tauri::command]
#[specta::specta]
fn state(cockpit: State<'_, Cockpit>) -> View {
    cockpit.shared.view()
}

/// Every harness AiN can drive, and whether it is installed.
#[tauri::command]
#[specta::specta]
fn harnesses() -> Vec<Harness> {
    detect()
}

#[tauri::command]
#[specta::specta]
fn ask(app: AppHandle, cockpit: State<'_, Cockpit>, text: String) -> Res<()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }
    // A typed instruction interrupts a reply being read.
    let _ = crate::features::tts::hush(&app);
    cockpit.send(Input::Prompt(text.into()))
}

#[tauri::command]
#[specta::specta]
fn cancel(cockpit: State<'_, Cockpit>) -> Res<()> {
    cockpit.send(Input::Cancel)
}

/// Answers the tool call waiting under `id`.
#[tauri::command]
#[specta::specta]
fn answer(cockpit: State<'_, Cockpit>, id: u32, allow: bool) -> Res<()> {
    cockpit.send(Input::Answer { id, allow })
}

/// Starts or stops listening, as the talk shortcut does (the tab's microphone button taps it).
#[tauri::command]
#[specta::specta]
fn talk(cockpit: State<'_, Cockpit>, command: listen::Command) -> Res<()> {
    cockpit.talk.send(command)
}

/// Allows the tool call waiting under `id`, and from now on every call of that tool by this
/// harness: Settings lists it under "Always allowed", where removing it asks again.
#[tauri::command]
#[specta::specta]
fn always(app: AppHandle, cockpit: State<'_, Cockpit>, id: u32) -> Res<()> {
    let view = cockpit.shared.view();
    let (Phase::Asking { ask }, Some(harness)) = (&view.phase, &view.harness) else { return Ok(()) };
    let Some(name) = ask.name.as_ref().filter(|_| ask.id == id) else { return Ok(()) };
    let entry = session::always_entry(harness, name);
    crate::common::lock(&cockpit.always).insert(entry.clone());
    settings::update(&app, |value| remember(value, &entry))?;
    cockpit.send(Input::Answer { id, allow: true })
}

/// Which of the MCP servers' secrets are saved, without reading them out.
#[tauri::command]
#[specta::specta]
async fn mcp_secrets(keys: Vec<String>) -> Res<Vec<bool>> {
    mcp_keys(&keys)?;
    tauri::async_runtime::spawn_blocking(move || secrets::saved_of(FEATURE, &keys)).await.map_err(|_| crate::Error::WorkerGone)?
}

/// Saves an MCP server's secret in the credential store; an empty value removes it.
#[tauri::command]
#[specta::specta]
async fn set_mcp_secret(app: AppHandle, key: String, value: String) -> Res<()> {
    mcp_keys(std::slice::from_ref(&key))?;
    tauri::async_runtime::spawn_blocking(move || secrets::save(&app, FEATURE, &key, &value)).await.map_err(|_| crate::Error::WorkerGone)?
}

/// The cockpit's commands only reach its MCP servers' secrets (`mcp::secret_key`).
fn mcp_keys(keys: &[String]) -> Res<()> {
    match keys.iter().find(|k| !k.starts_with("mcp-")) {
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

/// Forgets the conversation and stops the harness.
#[tauri::command]
#[specta::specta]
fn reset(cockpit: State<'_, Cockpit>) -> Res<()> {
    cockpit.send(Input::Reset)
}

crate::ipc::cockpit!();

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
async fn drive(app: AppHandle, shared: Arc<Shared>, inputs: Inputs, always: Always) {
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
        let options = Options::read(&settings::current(&app));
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
        let mcp = match servers(&options.mcp).await {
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

/// The MCP servers saved in `raw`, their secrets read from the credential store (which may wait on
/// a system prompt: off the async runtime).
async fn servers(raw: &str) -> Result<Vec<agent_client_protocol::v1::schema::McpServer>, String> {
    let specs = mcp::read(raw)?;
    let read = move || mcp::servers(&specs, &|key| secrets::secret(FEATURE, key).map_err(|e| e.to_string()));
    tauri::async_runtime::spawn_blocking(read).await.map_err(|e| e.to_string())?
}

pub fn init() -> TauriPlugin<Wry> {
    ipc().plugin(|app| {
        let shared = Shared::new(Arc::new(Emit(app.clone())));
        let (tx, rx) = mpsc::unbounded_channel();
        let talk =
            listen::Talk { app: app.clone(), shared: Arc::clone(&shared), inputs: tx.clone(), generation: Arc::new(AtomicU64::new(0)) };
        let worker =
            crate::common::worker::spawn("cockpit-talk", TICK, listen::Mic::default, move |mic, command| mic.step(&talk, command))?;
        let always: Always = Arc::new(std::sync::Mutex::new(always_allowed(&settings::current(app))));
        app.manage(Cockpit { shared: Arc::clone(&shared), inputs: tx, talk: worker, always: Arc::clone(&always) });
        let handle = app.clone();
        popup::Action::listen_any(app, move |event| {
            if event.payload.command == TALK
                && let Err(e) = handle.state::<Cockpit>().talk.send(listen::command_for(event.payload.kind))
            {
                eprintln!("island: cockpit: {e}");
            }
        });
        tauri::async_runtime::spawn(drive(app.clone(), shared, Arc::new(AsyncMutex::new(rx)), Arc::clone(&always)));
        // Another harness, folder, policy or MCP list: the next prompt starts a fresh session with
        // it. The tools always allowed change in place: answering "Always" mustn't end the session.
        let (handle, last) = (app.clone(), std::sync::Mutex::new(Options::read(&settings::current(app))));
        SettingsChanged::listen_any(app, move |event| {
            *crate::common::lock(&always) = always_allowed(&event.payload.0.0);
            let next = Options::read(&event.payload.0.0);
            let mut last = crate::common::lock(&last);
            if *last != next {
                *last = next;
                let _ = handle.state::<Cockpit>().send(Input::Reset);
            }
        });
        Ok(())
    })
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
        assert!(mcp_keys(&["mcp-calendar-TOKEN".into()]).is_ok());
        assert!(mcp_keys(&["mcp-a-B".into(), "openai".into()]).is_err());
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
                "voice": { "state": "off" }
            })
        );
    }
}
