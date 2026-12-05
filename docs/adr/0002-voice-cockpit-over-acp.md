# ADR-0002: A voice cockpit over any agent harness, through ACP

Date: 2026-12-05 · Status: Proposed · Deciders: Satcom

## Context

The owner wants a "cockpit": press a shortcut, say an instruction ("ajoute ce rendez-vous à mon
Google Calendar"), and an AI agent harness the user already runs (Claude Code, Codex, OpenCode,
Gemini CLI…) carries it out with the MCP servers the user connected (calendar, mail, drive…).
AiN must be a layer **over** any harness, not one more harness. The owner asked for ACP.

AiN already has most of the parts (ADR-0001):

| Need | Already in AiN |
| --- | --- |
| Shortcut, hold-to-talk | `shell::popup::Action` (`Press`/`Release`), `dictation::command_for(kind, hold)` |
| Speech to text, offline | `common::speech` (sherpa-onnx `OfflineRecognizer`, models in `SpeechModels`) or a provider's STT |
| Speak back | `features/tts` (local model or provider) |
| Secrets | `shell::secrets` (OS keyring) |
| A place for a new slice | `features/<id>` + `manifest.rs` + generated bindings |

## Standards surveyed (2026-12)

| Standard | Layer | Fit for "AiN drives a harness" |
| --- | --- | --- |
| **ACP** – Agent Client Protocol ([spec](https://agentclientprotocol.com)) | client (editor/UI) ↔ coding agent | **Yes.** JSON-RPC 2.0 over the agent's stdio; protocol version 1. The client spawns the agent, opens `session/new { cwd, mcpServers }`, sends `session/prompt`, streams `session/update` (message chunks, plan, `tool_call` with `kind`: read/edit/delete/execute/fetch…), and **answers `session/request_permission`** (`allow_once`/`allow_always`/`reject_once`/`reject_always`). `session/cancel`, `session/load`/`resume`, modes and models are standard. |
| **MCP** 2026-07-28 ([changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog)) | agent ↔ tools/data | **Complementary.** The harness is the MCP client; AiN only hands it the server list via ACP `mcpServers` (stdio, `http`; `sse` deprecated). The 2026-07-28 spec is stateless (no `initialize`), MRTR replaces server-initiated elicitation/sampling, DCR is deprecated for CIMD. |
| **A2A** (Linux Foundation) | agent ↔ agent, over HTTP, Agent Cards | No: remote, peer agents. Useful later if a harness is a hosted agent, not a local CLI. |
| **AG-UI** (CopilotKit) | agent backend ↔ web frontend, typed events over SSE | No: targets web apps built on an agent framework; coding CLIs don't speak it. |
| **A2UI** (Google) / **MCP Apps** | agent-generated UI | Not needed for voice; a possible later surface for rich confirmations. |
| **"Harness²"** (Google Research, Oct 2026, [arXiv:2610.14224](https://arxiv.org/abs/2610.14224), Apache-2.0) | research framework | **Not an integration standard.** It optimises a harness (prompts, tools, memory, skills) around a frozen model with a Propose–Probe–Compose loop, run as a Python CLI benchmark with OpenCode/Codex executors. It has no client/UI wire protocol. Idea worth keeping: keep the cockpit's own prompt/skills as data so they can be tuned later. |

Harness support for ACP (registry at agentclientprotocol.com, checked on npm and crates.io on 2026-12-05):

| Harness | How AiN launches it |
| --- | --- |
| Claude Code | adapter `npx @agentclientprotocol/claude-agent-acp` (0.115.0; was `@zed-industries/claude-code-acp`) |
| Codex CLI | adapter `npx @agentclientprotocol/codex-acp` (2.13.0) |
| OpenCode | native `opencode acp` |
| Gemini CLI | native `gemini --acp` (reference agent) |
| Copilot CLI, Goose, Cursor, Kiro, Junie… | native `… acp` / `--acp` |

Clients already doing what we want, minus the voice: Zed, JetBrains, Neovim, Emacs, Microsoft
Intelligent Terminal (June 2026).

## Decision

1. **AiN is an ACP client.** A new vertical slice `features/cockpit` spawns the user's chosen
   harness as a child process and talks ACP over its stdio, with the official Rust SDK
   [`agent-client-protocol`](https://crates.io/crates/agent-client-protocol) (5.6.x, crates.io →
   air-gap OK). AiN never calls a model itself for the cockpit; the harness does.
2. **AiN does not speak MCP.** It owns a list of MCP servers (Settings → Cockpit) and passes it in
   `session/new.mcpServers`, so one list serves every harness. Headers/env holding tokens are read
   from `shell::secrets` at spawn time and never written to `settings.json` (the ACP spec says
   the same). Harness-native MCP config keeps working; ours is added on top.
3. **Voice reuses the speech pipeline.** Hold the shortcut → microphone → `chunk::Chunker` →
   `speech::Recognizer` → **sink = cockpit** (a third sink beside delivery and transcript).
   Answers are spoken by `tts` when "speak replies" is on, and shown in the island.
4. **Side effects need a yes.** AiN answers `session/request_permission` itself:
   - `read`, `search`, `think`, `fetch` → auto-allow (setting, default on);
   - `edit`, `delete`, `move`, `execute`, `other` → a confirmation card in the island with the
     tool title and its arguments, answered by click **or by voice** ("oui"/"non", matched on a
     tiny local grammar, not the LLM); timeout → `reject_once`;
   - `allow_always` is offered only per tool name and stored per harness, revocable in Settings.
   Push-to-talk again while a turn runs → `session/cancel`.
5. **One session per harness, reused.** The cockpit keeps the harness process and its session warm
   (`session/resume` when supported) so "et décale-le d'une heure" keeps context; idle timeout
   like `persona`'s `IDLE`.

### Shape

```text
features/cockpit/                        (Rust slice; knows no other feature)
  mod.rs        Phase, commands, events (listed in manifest.rs), worker loop
  harness.rs    HarnessSpec { id, command, args, env } + presets; spawn/kill  ── port: trait Harness
  client.rs     impl acp::Client: on session_update, request_permission, (no fs/terminal caps)
  policy.rs     PermissionPolicy: ToolKind → Decision (pure, unit-tested)
  mcp.rs        McpServerSpec (stdio | http) → acp::McpServer, secrets resolved late
  voice.rs      yes/no grammar for confirmations (pure)
src/features/cockpit/  service.ts port, island glance (phase, transcript, streaming reply),
                       confirmation card, settings page (harness, MCP list, policy)
```

- `trait Harness { fn spawn(&self, spec) -> io::Result<Child> }` keeps tests on a fake agent
  (an in-process `acp::Agent` over a duplex pipe), so the flow is tested without any CLI.
- The ACP connection runs on `tauri::async_runtime`; the speech worker stays a sync thread and
  hands text over a channel, so `common::speech` stays untouched.
- New events: `CockpitPhaseChanged`, `CockpitUpdate` (chunk / plan / tool call),
  `PermissionAsked`; new commands: `answer_permission`, `cancel`, `set_harness`, `test_harness`.
- Client capabilities sent at `initialize`: no `fs`, no `terminal` (the harness keeps its own
  sandbox); `mcpCapabilities.http = true`.

## Phased plan

| Phase | Ships | Done when |
| --- | --- | --- |
| 0 | This ADR | merged |
| 1 | `features/cockpit` text-only: pick harness preset, type a prompt in the popup, stream the reply, permission cards | Claude Code, Codex and OpenCode each answer a prompt; fake-agent tests for policy, cancel, crash/restart |
| 2 | Voice in: hold-to-talk shortcut `cockpit.talk` → speech pipeline → prompt; voice yes/no on cards | a calendar event is created by voice, after a spoken "oui" |
| 3 | MCP passthrough UI: server list, secrets in keyring, per-harness `allow_always` | same Google Calendar MCP works under two harnesses with no harness-side config |
| 4 | Voice out (tts), session resume, idle shutdown, plugin SDK hook (`needs: ["cockpit"]`) so plugins can send prompts | ≥ 1 week of daily use |

## Consequences

- [+] Every ACP harness works with no per-harness code beyond a launch preset; new ones come from
  the ACP registry.
- [+] One MCP list for all harnesses; tokens stay in the keyring.
- [+] Fully local path possible: sherpa-onnx STT + a harness on a local model (OpenCode/Goose).
- [-] Claude Code and Codex need adapters run through `npx`: Node must be on the user's machine,
  and the air-gapped build is unaffected but an air-gapped **user** must pre-install them.
- [-] ACP over stdio only covers local agents; remote ACP (HTTP/WebSocket) is still a draft.
- [-] Permission prompts depend on the harness asking: an agent in a "bypass" mode can act
  without asking. The cockpit forces the default/ask mode via `session/set_mode` when offered and
  warns otherwise.
- [Risk] Voice misrecognition on a destructive action: mitigated by (4) – the card shows the parsed
  arguments, and only a yes/no grammar can confirm.

## Rejected alternatives

- **AiN as its own harness** (call providers + MCP directly): duplicates Claude Code/Codex, loses
  their skills/tools, and the owner asked for a layer over any harness.
- **Driving each CLI's own SDK/JSON stream** (`claude -p --output-format stream-json`, `codex exec
  --json`): one adapter per CLI, no common permission flow.
- **A2A / AG-UI as the client protocol**: no coding CLI speaks them as a local subprocess.
- **Harness²**: a harness optimiser, not an interface.

## Seven-principle review

| Principle | Answer |
| --- | --- |
| Abstraction | ACP is the port; `Harness` and `PermissionPolicy` are traits/pure fns |
| Modularity | One new slice; reuses `common::speech`, `shell::secrets`; no feature-to-feature imports |
| Naming | Commands/events in `manifest.rs`; harness presets by id |
| Caching | Warm harness process and session; idle timeout |
| Virtualization | Windows and Linux; child processes via `std::process` |
| Concurrency | Speech worker (sync) → channel → ACP task (async); one turn at a time per session |
| Request and response | Permission timeout → reject; harness crash → phase `Failed`, restart on next press; `session/cancel` on re-press |
| Security | Side-effecting tools confirmed; secrets late-bound from keyring; no fs/terminal capability granted |
