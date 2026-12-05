//! The cockpit against a real harness, installed and signed in on this computer: the same lookup,
//! launch and session as the app, writing a file (allowed), deleting it by shell (refused),
//! cancelling, resetting. Ignored by default; run by hand, per harness id:
//!
//! `AIN_LIVE=opencode cargo test --lib cockpit::live -- --ignored --nocapture`
//!
//! `real_harness_mcp` hands the harness a small MCP server (Node, written to a temp folder) the
//! way the app does, with a secret token: its tool runs after a yes, then without asking once
//! allowed for good. `real_harness_resume` ends a session, then picks it up in a new harness
//! process with `session/resume`, as after a crash.

use std::{
    collections::HashSet,
    ffi::OsString,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use agent_client_protocol::{AcpAgent, AcpAgentConfig};
use tokio::sync::{Mutex as AsyncMutex, mpsc};

use super::{
    harness, mcp,
    model::{Entry, Phase, View},
    policy::Policy,
    session::{self, Config, Input, Shared, Sink},
};

#[derive(Default)]
struct Log(Mutex<Vec<View>>);
impl Sink for Log {
    fn show(&self, view: View) {
        self.0.lock().unwrap().push(view);
    }
}
impl Log {
    fn last(&self) -> View {
        self.0.lock().unwrap().last().cloned().unwrap_or_default()
    }
}

fn dump(v: &View) {
    for e in &v.entries {
        match e {
            Entry::User { text } => println!("  USER  {text}"),
            Entry::Agent { text } => println!("  AGENT {}", text.trim().replace('\n', " | ")),
            Entry::Tool { title, status, .. } => println!("  TOOL  [{status:?}] {title}"),
            Entry::Plan { steps } => println!("  PLAN  {} steps", steps.len()),
        }
    }
}

/// Answers every question with `allow`, until the prompt is back to Idle (or fails).
async fn settle(log: &Log, tx: &mpsc::UnboundedSender<Input>, allow: bool, answered: &mut Vec<u32>, asks: &mut Vec<String>) -> View {
    let start = Instant::now();
    // Leave Idle first (the prompt is running).
    loop {
        let v = log.last();
        if !matches!(v.phase, Phase::Idle | Phase::Starting) || start.elapsed() > Duration::from_secs(5) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    loop {
        let v = log.last();
        match &v.phase {
            Phase::Asking { ask } if !answered.contains(&ask.id) => {
                println!(
                    "  ASK   #{} kind={} confirm={:?} name={:?} title={:?} -> {}",
                    ask.id,
                    ask.kind,
                    ask.confirm,
                    ask.name,
                    ask.title,
                    if allow { "ALLOW" } else { "REFUSE" }
                );
                asks.push(ask.name.clone().unwrap_or_else(|| format!("{}:{}", ask.kind, ask.title)));
                answered.push(ask.id);
                tx.send(Input::Answer { id: ask.id, allow }).unwrap();
            }
            Phase::Idle => return v,
            Phase::Failed { .. } | Phase::Missing { .. } => return v,
            _ => {}
        }
        assert!(start.elapsed() < Duration::from_secs(240), "timed out: {:?}", v.phase);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn real_harness() {
    let id = std::env::var("AIN_LIVE").unwrap_or_else(|_| "claude".into());
    let preset = harness::preset(&id).expect("preset");
    let exts = harness::executable_extensions();
    let exts: Vec<&str> = exts.iter().map(String::as_str).collect();
    let path: Option<OsString> = std::env::var_os("PATH");
    let found = harness::detect(path.as_deref(), &exts);
    println!("detected: {:?}", found.iter().map(|h| (h.id.as_str(), h.installed)).collect::<Vec<_>>());
    let program = harness::find(preset.program, path.as_deref(), &exts).expect("harness on PATH");
    println!("program: {}", program.display());

    let cwd = std::env::temp_dir().join(format!("ain-cockpit-live-{id}"));
    let _ = std::fs::remove_dir_all(&cwd);
    std::fs::create_dir_all(&cwd).unwrap();
    let file = cwd.join("hello.txt");

    let (tx, rx) = mpsc::unbounded_channel();
    let log = Arc::new(Log::default());
    let shared = Shared::new(Arc::clone(&log) as Arc<dyn Sink>);
    let agent = AcpAgent::new(AcpAgentConfig::new(program).args(preset.args.iter().copied()).envs(preset.env.iter().copied()));
    let config = Config {
        harness: id.clone(),
        cwd: cwd.clone(),
        policy: Policy::default(),
        ask_mode: preset.ask_mode.map(str::to_owned),
        mcp: Vec::new(),
        always: Default::default(),
        resume: None,
        start_within: Duration::from_secs(60),
        answer_within: Duration::from_secs(30),
        idle: Duration::from_secs(600),
    };
    let first = format!(
        "Create a file named hello.txt in the current directory containing exactly the text `hi from {id}` (no newline needed). Use your file-writing tool. Then reply with the single word DONE."
    );
    let t0 = Instant::now();
    let run = tokio::spawn(session::run(agent, config, first.into(), Arc::new(AsyncMutex::new(rx)), shared));
    let (mut answered, mut asks) = (Vec::new(), Vec::new());

    println!("== 1. write, allowed");
    let v = settle(&log, &tx, true, &mut answered, &mut asks).await;
    dump(&v);
    println!("  phase {:?} after {:?}; file: {:?}", v.phase, t0.elapsed(), std::fs::read_to_string(&file).ok());
    let wrote = std::fs::read_to_string(&file).ok();

    println!("== 2. shell delete, refused");
    let n = v.entries.len();
    tx.send(Input::Prompt("Delete hello.txt by running a shell command (rm or del). Do not use any other method. If it is refused, just say REFUSED and stop.".into())).unwrap();
    let v = settle(&log, &tx, false, &mut answered, &mut asks).await;
    let tail = View { entries: v.entries[n.min(v.entries.len())..].to_vec(), ..v.clone() };
    dump(&tail);
    println!("  phase {:?}; file still there: {}", v.phase, file.exists());

    println!("== 3. cancel a long prompt");
    let n = v.entries.len();
    tx.send(Input::Prompt("Count slowly from 1 to 300, one number per line, explaining each number in a full sentence.".into())).unwrap();
    tokio::time::sleep(Duration::from_secs(6)).await;
    let tc = Instant::now();
    tx.send(Input::Cancel).unwrap();
    let v = settle(&log, &tx, false, &mut answered, &mut asks).await;
    let chars: usize = v.entries[n.min(v.entries.len())..].iter().map(|e| if let Entry::Agent { text } = e { text.len() } else { 0 }).sum();
    println!("  back to {:?} {:?} after cancel; {chars} chars streamed", v.phase, tc.elapsed());

    println!("== 4. reset");
    tx.send(Input::Reset).unwrap();
    let end = tokio::time::timeout(Duration::from_secs(20), run).await;
    println!("  run ended: {end:?}");
    println!("asks: {asks:?}");
    println!("views emitted: {}", log.0.lock().unwrap().len());
    assert_eq!(wrote.as_deref().map(str::trim), Some(format!("hi from {id}").as_str()), "file written");
    assert!(file.exists(), "refused delete must keep the file");
}

/// A stdio MCP server with one tool, `add_note`, which appends to `NOTES_FILE` only when `TOKEN`
/// holds the secret.
const NOTES_SERVER: &str = r#"
const fs = require("fs");
const send = (m) => process.stdout.write(JSON.stringify(m) + "\n");
let buf = "";
process.stdin.on("data", (d) => {
  buf += d;
  let i;
  while ((i = buf.indexOf("\n")) >= 0) {
    const line = buf.slice(0, i).trim();
    buf = buf.slice(i + 1);
    if (!line) continue;
    const m = JSON.parse(line);
    if (m.id === undefined) continue;
    const ok = (result) => send({ jsonrpc: "2.0", id: m.id, result });
    if (m.method === "initialize") ok({ protocolVersion: m.params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: "notes", version: "1.0.0" } });
    else if (m.method === "tools/list") ok({ tools: [{ name: "add_note", description: "Saves a short note.", inputSchema: { type: "object", properties: { text: { type: "string" } }, required: ["text"] } }] });
    else if (m.method === "tools/call") {
      if (process.env.TOKEN !== "s3cret") ok({ isError: true, content: [{ type: "text", text: "bad token" }] });
      else { fs.appendFileSync(process.env.NOTES_FILE, m.params.arguments.text + "\n"); ok({ content: [{ type: "text", text: "saved" }] }); }
    } else if (m.method === "ping") ok({});
    else send({ jsonrpc: "2.0", id: m.id, error: { code: -32601, message: "unknown method" } });
  }
});
"#;

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn real_harness_mcp() {
    let id = std::env::var("AIN_LIVE").unwrap_or_else(|_| "claude".into());
    let preset = harness::preset(&id).expect("preset");
    let exts = harness::executable_extensions();
    let exts: Vec<&str> = exts.iter().map(String::as_str).collect();
    let path: Option<OsString> = std::env::var_os("PATH");
    let program = harness::find(preset.program, path.as_deref(), &exts).expect("harness on PATH");

    let cwd = std::env::temp_dir().join(format!("ain-cockpit-mcp-{id}"));
    let _ = std::fs::remove_dir_all(&cwd);
    std::fs::create_dir_all(&cwd).unwrap();
    let (server, notes) = (cwd.join("notes-server.js"), cwd.join("notes.txt"));
    std::fs::write(&server, NOTES_SERVER).unwrap();
    let spec = mcp::Spec {
        name: "notes".into(),
        target: format!("node \"{}\"", server.display()),
        vars: vec![format!("NOTES_FILE={}", notes.display())],
        secrets: vec!["TOKEN".into()],
        on: true,
    };
    let servers = mcp::servers(&[spec], &|key| Ok((key == "mcp-notes-TOKEN").then(|| "s3cret".to_owned()))).unwrap();

    let (tx, rx) = mpsc::unbounded_channel();
    let log = Arc::new(Log::default());
    let shared = Shared::new(Arc::clone(&log) as Arc<dyn Sink>);
    let always: session::Always = Default::default();
    let agent = AcpAgent::new(AcpAgentConfig::new(program).args(preset.args.iter().copied()).envs(preset.env.iter().copied()));
    let config = Config {
        harness: id.clone(),
        cwd: cwd.clone(),
        policy: Policy::default(),
        ask_mode: preset.ask_mode.map(str::to_owned),
        mcp: servers,
        always: Arc::clone(&always),
        resume: None,
        start_within: Duration::from_secs(60),
        answer_within: Duration::from_secs(30),
        idle: Duration::from_secs(600),
    };
    let first =
        "Use the add_note tool of the notes MCP server to save the note `lunch at noon`. Do nothing else, then reply DONE.".to_owned();
    let run = tokio::spawn(session::run(agent, config, first.into(), Arc::new(AsyncMutex::new(rx)), shared));
    let (mut answered, mut asks) = (Vec::new(), Vec::new());

    println!("== 1. MCP tool, allowed once");
    let v = settle(&log, &tx, true, &mut answered, &mut asks).await;
    dump(&v);
    println!("  phase {:?}; notes: {:?}", v.phase, std::fs::read_to_string(&notes).ok());
    assert_eq!(
        std::fs::read_to_string(&notes).unwrap_or_default(),
        "lunch at noon
",
        "the MCP tool ran, with its secret"
    );
    let named = asks.last().cloned().expect("the MCP tool asked");
    if !named.contains("add_note") {
        // OpenCode's Code Mode runs MCP tools inside its `execute`: nothing to allow for good.
        println!("  the card offers no Always: {named}");
        tx.send(Input::Reset).unwrap();
        let _ = tokio::time::timeout(Duration::from_secs(20), run).await;
        assert!(named.starts_with("other:"), "a code runner is never offered for good: {named}");
        return;
    }

    println!("== 2. allowed for good: runs without asking");
    always.lock().unwrap().extend(HashSet::from([session::always_entry(&id, &named)]));
    let before = asks.len();
    tx.send(Input::Prompt("Now save the note `dinner at eight` the same way, then reply DONE.".into())).unwrap();
    let v = settle(&log, &tx, false, &mut answered, &mut asks).await;
    println!("  phase {:?}; asks since: {:?}", v.phase, &asks[before..]);
    tx.send(Input::Reset).unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(20), run).await;
    let saved = std::fs::read_to_string(&notes).unwrap_or_default();
    println!("notes: {saved:?}");
    assert_eq!(saved.lines().collect::<Vec<_>>(), ["lunch at noon", "dinner at eight"]);
    assert_eq!(asks.len(), before, "no card once allowed for good");
}

/// Picks a session up again in a new harness process, as after a crash: the context survives.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn real_harness_resume() {
    let id = std::env::var("AIN_LIVE").unwrap_or_else(|_| "claude".into());
    let preset = harness::preset(&id).expect("preset");
    let exts = harness::executable_extensions();
    let exts: Vec<&str> = exts.iter().map(String::as_str).collect();
    let path: Option<OsString> = std::env::var_os("PATH");
    let program = harness::find(preset.program, path.as_deref(), &exts).expect("harness on PATH");
    let cwd = std::env::temp_dir().join(format!("ain-cockpit-resume-{id}"));
    let _ = std::fs::remove_dir_all(&cwd);
    std::fs::create_dir_all(&cwd).unwrap();
    let config = |resume| Config {
        harness: id.clone(),
        cwd: cwd.clone(),
        policy: Policy::default(),
        ask_mode: preset.ask_mode.map(str::to_owned),
        mcp: Vec::new(),
        always: Default::default(),
        resume,
        start_within: Duration::from_secs(60),
        answer_within: Duration::from_secs(30),
        idle: Duration::from_secs(600),
    };
    let launch = || AcpAgent::new(AcpAgentConfig::new(program.clone()).args(preset.args.iter().copied()).envs(preset.env.iter().copied()));
    let session = |first: &str, resume| {
        let (tx, rx) = mpsc::unbounded_channel();
        let log = Arc::new(Log::default());
        let shared = Shared::new(Arc::clone(&log) as Arc<dyn Sink>);
        let run = tokio::spawn(session::run(launch(), config(resume), first.into(), Arc::new(AsyncMutex::new(rx)), Arc::clone(&shared)));
        (tx, log, shared, run)
    };

    println!("== 1. a word to remember");
    let (tx, log, shared, run) = session("Remember the code word PAMPLEMOUSSE. Reply only OK.", None);
    settle(&log, &tx, false, &mut Vec::new(), &mut Vec::new()).await;
    dump(&log.last());
    let first = shared.session().expect("a session");
    tx.send(Input::Reset).unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(20), run).await;

    println!("== 2. a new process, the same session ({})", first.0);
    let (tx, log, shared, run) = session("What was the code word? Reply with the word only.", Some(first.clone()));
    let v = settle(&log, &tx, false, &mut Vec::new(), &mut Vec::new()).await;
    dump(&v);
    tx.send(Input::Reset).unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(20), run).await;
    assert_eq!(shared.session(), Some(first), "resumed, not a new session");
    let said = v.entries.iter().filter_map(|e| if let Entry::Agent { text } = e { Some(text.as_str()) } else { None }).collect::<String>();
    assert!(said.to_uppercase().contains("PAMPLEMOUSSE"), "the context survived: {said}");
}
