//! The cockpit against a real harness, installed and signed in on this computer: the same lookup,
//! launch and session as the app, writing a file (allowed), deleting it by shell (refused),
//! cancelling, resetting. Ignored by default; run by hand, per harness id:
//!
//! `AIN_LIVE=opencode cargo test --lib cockpit::live -- --ignored --nocapture`

use std::{
    ffi::OsString,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use agent_client_protocol::{AcpAgent, AcpAgentConfig};
use tokio::sync::{Mutex as AsyncMutex, mpsc};

use super::{
    harness,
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
                    "  ASK   #{} kind={} confirm={:?} title={:?} -> {}",
                    ask.id,
                    ask.kind,
                    ask.confirm,
                    ask.title,
                    if allow { "ALLOW" } else { "REFUSE" }
                );
                asks.push(format!("{}:{}", ask.kind, ask.title));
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
        start_within: Duration::from_secs(60),
        answer_within: Duration::from_secs(30),
        idle: Duration::from_secs(600),
    };
    let first = format!(
        "Create a file named hello.txt in the current directory containing exactly the text `hi from {id}` (no newline needed). Use your file-writing tool. Then reply with the single word DONE."
    );
    let t0 = Instant::now();
    let run = tokio::spawn(session::run(agent, config, first, Arc::new(AsyncMutex::new(rx)), shared));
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
