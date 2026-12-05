# ADR-0002: A voice cockpit over any agent harness, through ACP

Date: 2026-12-05 · Status: Accepted · Deciders: Satcom (choices settled in a design review, 2026-12-05)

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
   air-gap OK). AiN never calls a model itself for the cockpit; the harness does, for every
   request (no local intents for now).
   - **One harness is active at a time**, picked in Settings. On first run AiN detects the
     installed ones (on `PATH`) and preselects Claude Code if it is there. Routing by voice
     ("demande à Codex…") is deferred.
   - **Adapters must be installed globally** (`claude-agent-acp`, `codex-acp`). AiN never runs
     `npx` and downloads nothing; when one is missing it shows the install command.
   - **Working directory:** `~/AiN/cockpit` by default (no code in it), changeable in Settings.
2. **AiN does not speak MCP.** It owns a list of MCP servers (Settings → Cockpit) and passes it in
   `session/new.mcpServers`. That list is **added to** the harness's own MCP config, which AiN
   neither imports nor shows. Headers/env holding tokens are read from `shell::secrets` at spawn
   time and never written to `settings.json` (the ACP spec says the same).
   In phase 3 a server is a name, a command line or an `http(s)://` URL, `NAME=value` variables (environment for a command,
   headers for a URL), and the names of secret variables, kept as `cockpit/mcp-<server>-<NAME>`.
   A missing secret, or a URL for a harness without `mcpCapabilities.http`, fails the session
   with a message saying what to fix.
3. **Voice reuses the speech pipeline.** Hold the shortcut → microphone → `chunk::Chunker` →
   `speech::Recognizer` → **sink = cockpit** (a third sink beside delivery and transcript).
   - STT is **local first**: the dictation's sherpa-onnx model, multilingual with automatic
     language detection (Whisper, SenseVoice). With no model downloaded, it falls back to the
     provider's STT.
   - Replies are **spoken by `tts` only when the request came by voice**. Otherwise they are only
     shown. Phase 4 reads the turn's last message, its answer after the tool calls, without the
     markdown (code blocks skipped, links read as their text), cut after a sentence at about 400
     characters. Talking or typing stops it; nothing is read while `tts` has no voice set up; a
     setting turns it off.
   - UI: the island **pill** shows the phase (listening, thinking, waiting for your yes). A click
     opens the **popup** with the full streamed reply.
4. **Side effects need a yes.** AiN answers `session/request_permission` itself
   (`PermissionPolicy`, pure and unit-tested):

   | Tool call | Answer |
   | --- | --- |
   | `read`, `search`, `think`, `fetch` | auto-allow (setting, default on) |
   | `edit`, `move`, or `execute`/`other` that creates or changes something | card, confirmed by **voice** ("oui"/"non", a tiny local grammar, not the LLM) **or click** |
   | `delete`, or a tool whose name matches the **destructive keywords** (`send`, `delete`, `remove`, `pay`, …, editable in Settings) | card, confirmed **by click only** |
   | `other` tool matching nothing known | card, **click only** |
   | no answer after **30 s** | `reject_once`, and a toast says the action was cancelled |

   `allow_always` is offered only per tool name and stored per harness, revocable in Settings.
   Push-to-talk again while a turn runs → `session/cancel`.

   Phase 2 settles two details. The talk shortcut is `Ctrl+Alt+J`. A spoken "non" also refuses a
   click-only card, since refusing never acts; only its yes needs the click.

   Phase 3 settles how "always" works. AiN remembers it itself, as `harness:tool name` in the
   cockpit's settings, and answers `allow_once`; the harness's own `allow_always` would be
   invisible to Settings and couldn't be revoked there. A card offers **Always** (a click, never
   voice) only for a tool the harness names (ACP's `toolCall.name`; Claude Code sends
   `mcp__notes__add_note`). It is never offered for a delete, a destructive keyword, or a shell or
   code runner: OpenCode's Code Mode runs every MCP tool inside one `execute`, so its MCP calls
   ask every time.
5. **One session per harness, reused.** The cockpit keeps the harness process and its session warm
   (`session/resume` when supported), so "et décale-le d'une heure" keeps context. The session
   is **reset after 10 minutes idle**, like `persona`'s `IDLE`.

   Phase 4 settles when resume applies. The cockpit keeps the harness running between prompts,
   so a session only needs resuming when the harness stopped mid-conversation: the next prompt
   starts it again with `session/resume` (Claude Code and OpenCode both offer it), and the
   conversation goes on. "New", a settings change and 10 minutes idle still start afresh. A
   harness that can't resume, or no longer has the session, gets a new one; the transcript stays.
6. **Plugins can't drive the cockpit yet.** A `needs: ["cockpit"]` SDK service ships only after
   store plugins are sandboxed (`island.version = 2`, ADR-0001 Action 3).

### Shape

```text
features/cockpit/                        (Rust slice; knows no other feature)
  mod.rs        Phase, commands, events (listed in manifest.rs), worker loop
  harness.rs    HarnessSpec { id, command, args, env } + presets; detect on PATH; spawn/kill  ── port: trait Harness
  client.rs     impl acp::Client: on session_update, request_permission, (no fs/terminal caps)
  policy.rs     PermissionPolicy: (ToolKind, tool name, keywords) → Auto | Voice | Click (pure)
  mcp.rs        McpServerSpec (stdio | http) → acp::McpServer, secrets resolved late
  voice.rs      yes/no grammar for confirmations (pure)
  listen.rs     hold-to-talk: microphone → chunker → recognizer → prompt, or the card's answer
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
| 1 | `features/cockpit` text-only: detect harnesses, type a prompt in the popup, stream the reply, permission cards (click), 30 s timeout | Claude Code, Codex and OpenCode each answer a prompt; fake-agent tests for policy, cancel, crash/restart |
| 2 | Voice in: hold-to-talk shortcut `cockpit.talk` → speech pipeline → prompt; voice yes/no on cards | a calendar event is created by voice, after a spoken "oui" |
| 3 | MCP passthrough UI: server list, secrets in keyring, destructive keywords, per-harness `allow_always` | same Google Calendar MCP works under two harnesses with no harness-side config |
| 4 | Voice out (tts, voice requests only), session resume, 10 min idle reset | ≥ 1 week of daily use |
| 5 | Plugin SDK service `needs: ["cockpit"]`, after the plugin sandbox (`island.version = 2`) | a sandboxed plugin sends a prompt and gets the confirmation flow |

## Consequences

- [+] Every ACP harness works with no per-harness code beyond a launch preset; new ones come from
  the ACP registry.
- [+] One MCP list for all harnesses; tokens stay in the keyring.
- [+] Fully local path possible: sherpa-onnx STT + a harness on a local model (OpenCode/Goose).
- [-] Claude Code and Codex need adapters the user installs globally (Node required). The
  air-gapped build is unaffected, and AiN never downloads them at run time.
- [-] ACP over stdio only covers local agents; remote ACP (HTTP/WebSocket) is still a draft.
- [-] Permission prompts depend on the harness asking: an agent in a "bypass" mode can act
  without asking. Tried on real installs (2026-12-05), neither Claude Code nor OpenCode asked
  anything by default. Each preset now says how to make its harness ask:
  - Claude Code opens in the user's default mode (`auto` here), so the cockpit switches it to
    `default` via `session/set_mode`. A refused switch fails the session.
  - OpenCode has no modes, so it starts with `OPENCODE_CONFIG_CONTENT={"permission":"ask"}`.

  Codex has no such setting yet. The user's own allow-lists (Claude Code's `permissions.allow`)
  still apply.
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
