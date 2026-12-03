# ADR-0001: Adopt the architecture picks for AiN

Date: 2026-12-03 · Status: Accepted · Deciders: Satcom

## Context

AiN is a desktop widget bar (a "dynamic island") for Windows and Linux: a Tauri app whose Rust
backend talks to the OS and whose TypeScript frontend draws the island, its windows, and the
plugins users install from the community store. One maintainer owns releases; every merge to
`main` with a green CI publishes.

This is a refactor. The axes below record the running system, then the change this ADR makes.
Where the owner left a choice open, the most useful option was taken (owner's instruction,
2026-12-03).

| # | Intake answer |
| --- | --- |
| 1 | Refactor |
| 2 | A desktop island (media, volume, stats, clipboard, dictation, zones…) for desktop users, extensible by plugins |
| 3 | No, it ships to users |
| 4 | One person |
| 5 | Desktop: Windows 11 and Linux (X11, Wayland), x64 |
| 6 | Each user, on their own computer |
| 7 | One instance per user session |
| 8, 8a | No scaling: one user, interactive load |
| 8b | Local: settings.json, clipboard history, downloaded models (GBs) |
| 8c | n/a |
| 9 | Files in the app's data folder; secrets in the OS keyring; live state in memory |
| 10 | n/a: the updater restarts the app |
| 11 | Must run offline (local models, models source) and build air-gapped (registry proxies only) |
| 12 | Yes: zones' drag state machine, notification rules, dictation sessions, model downloads |
| 13 | Each feature (`features/<id>`), the shell, the plugin SDK |
| 14 | Dictation, spelling, transcript, palette and screenshot use clipboard; transcript uses dictation's speech models |
| 15 | OS APIs (Core Audio, MPRIS, PipeWire, portals, X11/DWM), AI providers (OpenAI-compatible HTTP), local models (sherpa-onnx, llama.cpp), OS keyring, release host, community store |
| 15a | No: one process |
| 16 | Yes: one backend per OS behind a trait, fakes in tests and previews |
| 17 | No |
| 18 | No |
| 19 | Backend workers publishing state to the UI; toasts; notifications |
| 20 | Settings changed, a shortcut pressed, a model changed, a notification posted |
| 21 | Yes: plugins from the plugins folder and the community store |
| 22 | Yes for dictation and transcript (audio → chunks → recognizer → sink); read aloud and persona are staged too |
| 23 | UNKNOWN — @Satcom — review 2027-01-03 |
| 24 | No: one feature change mostly stays in its folder (plus `manifest.rs` and capabilities) |
| 25 | Yes, before this ADR: notifications imported clipboard's internals, transcript dictation's, delivery the clipboard feature and the popup shell |
| 26 | Yes: 100% frontend coverage gate, Rust tests per feature, e2e and VM tests |
| 27 | Incremental: every merge ships |
| 28 | Widgets (pill glance, tab), shortcut commands, notification hooks, options, AI calls |
| 29 | Strangers (community store) |
| 30 | At runtime (turned on in Settings; an update needs a restart) |
| 31 | Add only: a plugin can't take a built-in feature's id |
| 32 | `island.version` is the SDK's major version: it changes only on a change that can break plugins |

## Options considered

| Axis | Options | Signal observed |
| --- | --- | --- |
| 1 Deployment unit | Modular monolith, core plus services, microservices, serverless | Q17 no, Q18 no, Q5 desktop |
| 2 Code organisation | Layered, vertical slices | Q12 yes |
| 3 Dependency direction | Direct, ports and adapters | Q16 yes |
| 4 Communication | Synchronous, asynchronous events | Q19, Q20 list interactions |
| 5 Extension | None, microkernel / plugins | Q21 yes; Q29 strangers |
| 6 Data flow | None, pipe-and-filter | Q22 yes for the speech features |

## Decision

| Axis | Pick | Deciding signal |
| --- | --- | --- |
| 1 Deployment unit | Modular monolith: one Tauri process | Q17 no, Q18 no |
| 2 Code organisation | Vertical slices: one folder per feature on each side (`features/<id>`), shared building blocks in `common/` (Rust) and `sdk/` (TS) | Q12 yes |
| 3 Dependency direction | Ports and adapters for external I/O: a `Backend` trait per OS-facing feature, the `service.ts` port per frontend feature, `TextClipboard` for delivery, `providers::Engine` for AI | Q16 yes |
| 4 Communication | Synchronous (Tauri commands), except: worker → UI state (`*Changed` events), settings changed, shortcut actions, notifications, toast sync | Q19, Q20 |
| 5 Extension | Microkernel: the shell is the core, built-in features and third-party plugins both use the SDK; third-party plugins are confined to the services they list in `needs` | Q21 yes |
| 6 Data flow | No pipeline, except the speech features: source (microphone, loopback) → `common::speech::chunk::Chunker` → `common::speech::Recognizer` (local or provider) → sink (`common::delivery`, transcript) | Q22 yes |

The layers and what each may use:

```text
frontend                      backend (src-tauri/src)
shell/windows/* (roots)       lib.rs (wires shell + features)
  shell  ─┐                     shell     ─┐
features ─┼─► sdk               features  ─┼─► common ─► platform
          └─► shell (ports)                └─► shell::{settings, net, providers}
```

- A feature reaches another feature only through its `index.ts` or `service.ts` (TS) or its `pub`
  items (Rust). Nothing in `common` knows a feature; features never call `shell::popup` or other
  shell windows.
- The SDK is a leaf: it imports neither the shell nor a feature. It is the plugin contract.

## Consequences

- [+] Vertical slices: a feature is added or removed in one folder per side.
- [+] Ports: every OS backend, AI provider and the clipboard can be faked; Linux CI tests Windows logic.
- [+] Pipe-and-filter for speech: dictation and transcript share one chunker, one recognizer and one
  model store (`speech::models`), instead of transcript reading dictation's internals.
- [+] Microkernel: users extend the island without a rebuild.
- [-] Events: phases are eventually consistent between the backend and the windows; every event is
  listed in `manifest.rs` so the bindings stay typed.
- [-] The SDK and `island.version` are a public contract: a breaking change bumps the version.
- [-] Plugins still run in the island's page with its permissions (see Action 3).
- [Action] Frontend boundaries are checked in CI and by prek: `bun run boundaries`
  (`.dependency-cruiser.cjs`, guard `tools/boundaries/check-boundaries.mjs`). dependency-cruiser
  18.9.0 cruises 0 modules on TypeScript 7.0.x and passes silently, so it runs from
  `tools/boundaries` with its own TypeScript 5.9.3, and the guard exits 2 when nothing was
  cruised. Proved 2026-12-03: clean tree exit 0; a feature importing `clipboard/format.ts` exit 1.
- [Action] Rust boundaries: today one crate, so only visibility and review hold them. Next step: a
  Cargo workspace with `platform` and `common` as crates, which first needs `shell::{settings, net,
  providers}` moved below `common` (they are its only upward dependencies).
- [Action] Plugin isolation (Q29 = strangers): run each store plugin in a sandboxed iframe that
  reaches the island only through a message-port RPC of the services it lists in `needs`, drawing
  through the SDK's DOM helpers. This changes `panel(root)`, so it ships as `island.version = 2`
  with version 1 plugins still loaded in-process behind the existing warning for one release cycle.

## Rejected alternatives

- Core plus extracted services, microservices: no part needs its own scaling, availability or
  release cadence (Q17 no); a desktop app has one user.
- Serverless functions: not stateless or idle (Q18 no), and it must run offline (Q11).
- Layered: the domain rules (Q12) would be spread over every layer.
- Direct dependencies: two OSes and AI providers per feature need swapping and faking (Q16).
- Pipe-and-filter everywhere: the other features are interactive state, not staged data.
- Clean / Onion: the domain is small per feature; ports and adapters is enough.

## Seven-principle review

| Principle | Answer |
| --- | --- |
| 1 Abstraction | Yes: each feature exposes its commands/events (`manifest.rs`) and `service.ts`, and hides its backends |
| 2 Modularity | Yes for the frontend (enforced). Rust: mostly; enforced by review until the workspace split |
| 3 Naming | Yes: `manifest.rs` lists every command and event; Tauri state is found by type; plugins by file name in the plugins folder |
| 4 Caching | Loaded models (`ModelStore`, unloaded after `KEEP_WARM` unless "keep loaded"); clipboard history (50 kept); provider tokens are read on every request, never cached. Stale: the community store list until refreshed — finding: no TTL |
| 5 Virtualization | Partly: Windows and Linux x64 only; macOS reports features "unsupported". GNOME Wayland needs the shell extension for zones |
| 6 Concurrency | Shared state is `Mutex`/atomics per feature (`common::lock` carries on after poison); each worker owns its OS objects; dictation and transcript drop stale decoders by session id. Finding: no list of every lock and its order |
| 7 Request and response | Providers: errors shown in the feature's phase; spelling falls back to dictionaries; downloads report `Status::Failed`; paste falls back to the clipboard. Finding: no explicit timeout on provider HTTP calls is documented |
| Security | Finding: store plugins run with the island's permissions (Action 3); secrets in the OS keyring, never in settings.json |
| Data consistency | Settings are one file written by the shell; features read it on `SettingsChanged` |
