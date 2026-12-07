# Architecture

AiN is a Tauri app: a Rust backend talks to the OS, and a TypeScript frontend draws the island
and its windows. The architecture decisions, and the rules below, are recorded in
[ADR-0001](adr/0001-adopt-architecture-picks.md) (the voice cockpit: [ADR-0002](adr/0002-voice-cockpit-over-acp.md)). Both sides are split the same way:

| | Frontend (`ain/src`) | Backend (`ain/src-tauri/src`) |
| --- | --- | --- |
| **shell**: the app itself | `shell/`: island host, layout, settings, shortcuts, the windows' entry points | `shell/`: island window, popup and capture overlay, settings file, tray, plugins folder |
| **features**: what the island shows | `features/<id>/`: one folder each, with its generated `bindings.ts` | `features/<id>`: one module each, with one backend per OS |
| **sdk**: the plugin API | `sdk/`: `definePlugin`, options, DOM and chart helpers | none |
| **common**: what features share | the SDK's helpers | `common/`: audio devices, model downloads (`models`, `download`), workers, live state, the selection, text delivery, the speech stage (`speech`) |

The shell knows no feature: it hosts whatever plugins it is given. Features build on the SDK and on
their own backend. The rules between them, checked by `bun run boundaries` (CI and prek) on the
frontend:

- a feature reaches another only through its `index.ts` or `service.ts`;
- the SDK imports neither the shell nor a feature: it is the plugin contract;
- only the windows' entry points (`shell/windows/*`) wire features into the shell;
- no runtime import cycles.

On the backend, `common` knows no feature (delivery copies through the `TextClipboard` port the
clipboard feature registers), and features reach the OS through `platform`, never through a shell
window.

## The contract between the two sides

[`src-tauri/src/manifest.rs`](../ain/src-tauri/src/manifest.rs) lists every command and
event once. From it:

- `build.rs` generates each plugin's permissions (`<plugin>:allow-<command>`, and a `default` set);
- each module registers its handlers with `crate::ipc::<plugin>!()`;
- `cargo test` regenerates the TypeScript bindings next to the frontend code
  (`src/features/<id>/bindings.ts`, `src/shell/bindings/<plugin>.ts`) with
  [tauri-specta](https://github.com/specta-rs/tauri-specta).

A command listed but not written fails to compile; one written but not listed is dead code, which
`clippy -D warnings` rejects; stale bindings fail CI. Commands that move raw bytes (screen captures,
images) can't be described by bindings: they're listed as `raw` and called by name, and a Rust test
checks that every name the frontend uses exists.

The frontend wraps each feature's bindings in a small *port* (`features/<id>/service.ts`), the
interface the feature's UI uses. Previews and tests swap in fakes of just that port.

## Platform backends

A feature that reads the OS keeps its OS code beside it, behind a small trait:

```text
features/volume/
  mod.rs      types, commands, the Backend trait, and the worker loop (all platforms)
  mixer.rs    logic every backend shares
  windows.rs  Core Audio
  linux.rs    PipeWire/PulseAudio, through pactl
```

`open()` picks the backend for the platform it was built for, or returns `None` where there is
none: the feature then reports "unsupported" (or nothing) instead of failing. The worker loop
(`Shared::poll`) is plain code tested against a fake backend, so recovering when a device
disappears is tested on every platform.

| Feature | Windows | Linux |
| --- | --- | --- |
| media | Media transport controls | MPRIS (D-Bus) |
| volume | Core Audio | PipeWire/PulseAudio (`pactl`) |
| privacy | Capability Access Manager | recording streams (`pactl`) and open `/dev/video*` |
| dictation | types the text | pastes it (Ctrl+V through the Remote Desktop portal, `xdotool`, `wtype` or `ydotool`), or types it when asked, else copies it |
| transcript | records the default output in loopback (WASAPI, through cpal) | records the default sink through PipeWire, in-process (cpal's PipeWire host; microphones and speakers stay on ALSA) |
| tts (read aloud), spelling | copies the selection (Ctrl+C), then puts the clipboard back | reads the primary selection |
| spelling's correction | types it over the selection | pastes it over the selection, as dictation does |
| popup paste | `SendInput` | the same tools |
| palette | the shell's Applications folder (Start menu apps), PowerShell, `shutdown.exe` and the power API | desktop entries, the first terminal found, logind and the session manager |
| zones | the foreground window, its frame from the DWM, `SetWindowPos` | EWMH through the X server; on GNOME's Wayland, AiN's GNOME Shell extension over D-Bus |
| shortcuts | the global-shortcut plugin | the same on X11; on Wayland, the desktop's GlobalShortcuts portal |
| clipboard, stats, capture | all platforms | |

Zones follow the pointer on a paced worker (`worker::spawn_paced`): every 15 ms while a window
is pressed, every 45 ms otherwise, not at all when dragging is off. The drag itself is a state
machine (`zones/drag.rs`) fed a `Desktop` trait, tested against a fake one; the geometry
(`zones/layout.rs`) is plain functions. The `zones` overlay window only draws what it is sent, and
during a drag it is shown without taking the focus from the window being dragged.

GNOME on Wayland lets no app see the pointer or move another's windows, so zones ship a small GNOME
Shell extension (`zones/gnome/`, written to the user's extensions folder from **Settings → Zones**):
it exposes `dev.satcom.AiN.Zones` on the session bus, says when a window is being moved, and moves
windows where it is asked. `zones/gnome.rs` is the `Desktop` that talks to it, and replaces an
installed copy that is older than the build.

On Wayland the shortcuts are bound through the XDG GlobalShortcuts portal (`shell/popup/portal.rs`),
on a thread of its own: AiN registers its app id, then binds every command with its label and
preferred trigger, and the desktop asks the user once. A press carries an activation token, which
the window it opens is given (`popup::focus`) so the desktop lets it take the focus.

Helpers several backends share live in `platform/`: `pactl` and the key tools on Linux, COM
and synthetic keys on Windows.

## AI providers

Settings → AI providers lists online services (OpenAI, Groq, Mistral) and the user's own
OpenAI-compatible servers (a gateway, vLLM, LocalAI…), kept in the settings' `providers`.
Each has a base URL and an authentication: none, or a bearer token (an API key or a JWT) read from
an environment variable or a file, read again on every request so a rotated token is picked up; an
expired JWT is refused before it is sent. Tokens never enter `settings.json`, only where to find them.

Every AI feature then picks its engine in its card: its own model on this computer (the default),
or a provider and that provider's model (and voice). The backend's `shell::providers` reads the
choice (`chosen(settings, feature)`) and speaks the provider's API (`/audio/transcriptions`,
`/audio/speech` in WAV, `/chat/completions`, `/models` for Settings' "Test connection"); dictation
sends each 30 s chunk, read aloud a few sentences at a time, spelling the selected text. Transcript runs on dictation's speech model (`common::speech::models`: one source → chunker → recognizer pipeline shared with dictation), or its own provider choice, and sends 8 s chunks, skipping silent ones. Spelling's own
engine is a language model (llama.cpp, linked statically) with Hunspell dictionaries as its fallback,
which also step in when a provider fails. Apart from the AI models, downloaded on request, everything
ships inside the app: the dictionaries are compiled in from `src-tauri/dictionaries/`. A new AI feature adds `engineOptions()` to its options, draws
`enginePanel` in its settings panel and matches on `providers::Engine` in its backend.

## Notifications

`shell/notifications.ts` is the notification center: plugins post with `host.notify`, the hooks of
plugins that need `notifications` run (`runHooks`), then the user's rules (`fate`: do not disturb,
its daily hours, muted sources) decide whether one shows or only goes to the history (50 kept).
`shell/notice-view.ts` draws what the center says to show, in the format picked in
Settings → Notifications:

- **in the pill**: it widens to show one at a time; a white dot left of the glances pulses slowly
  while some are unseen, and the Notifications tab lists the history;
- **bubbles**, under or beside the pill: the island's window has room for them
  (`geometry.ts`'s `bubbleCanvas`), and their rectangles join the pill's input region
  (`layout(canvas, region, extra)`; the backend's `HitArea` and Wayland input shape take a list);
- **toasts**, in a corner of the screen: their own window (`shell::toasts`, `toasts.html`), which
  never takes the focus. The island sends it what to show (`toasts:sync`), it sizes and places
  itself in the work area (above the taskbar or GNOME's top bar; a layer on Wayland desktops that
  have layer-shell, placed through XWayland on GNOME) and sends back what the user did;
- a **notifier** from a plugin file, drawn where bubbles go.

Bubbles and toasts share `notice-card.ts`: the pill's colors and curve, a Close column a sixth of
the card wide, actions beside it, announced to screen readers, closed with Escape, its timer paused
under the pointer or the keyboard, and reduced motion respected.

## Adding a feature

1. **Backend** (if it needs one): add `src-tauri/src/features/<id>.rs` (or a folder), register it in
   `features/mod.rs`, and list its commands and events in `manifest.rs`. Derive `serde` and
   `specta::Type` on what crosses the boundary, annotate commands with `#[tauri::command]` and
   `#[specta::specta]`, and end the module with `crate::ipc::<id>!();` before `init()`.
   OS-specific code goes behind a trait, as above.
2. Run `cargo test`: it writes `src/features/<id>/bindings.ts`.
3. **Permissions**: add `<id>:default` to the capabilities of the windows that use it
   (`src-tauri/capabilities/`).
4. **Frontend**: `src/features/<id>/service.ts` (the port over the bindings), `index.ts`
   (`definePlugin`), then add it to `features/services.ts`, the catalogue in `features/index.ts`,
   and, if it should show by default, `features/layout.ts`.
5. Tests: logic in plain functions next to the code (Rust `#[cfg(test)]`, TS `*.test.ts`).

## Plugins from the plugins folder

Third-party plugins are JavaScript files in the app's `plugins` folder, written against the SDK;
see [writing a plugin](plugins.md). The shell's `extensions` module finds them; the frontend's
`shell/extensions.ts` loads, checks and confines them:

- a file's code never runs until the user turns it on in Settings (they are tracked by file name,
  since a plugin's id is only known by running it);
- a plugin receives only the services it lists in `needs`, among those the app offers
  (`extensionRules` in `features/index.ts`; not clipboard history, screen captures, dictation or read aloud);
- each part of its widget is switched off the first time it throws, instead of breaking the island;
- it can't take a built-in feature's id; its shortcut commands open no window (surface `action`):
  they reach its widget's `onCommand`;
- `ai` asks the provider and model chosen under Settings → AI providers → Plugins (the options of
  `plugin-ai`, read by `providers::for_plugins`); none is chosen by default, so plugins can't send
  anything anywhere until the user says so.

It still runs in the island's page, with its permissions: the Settings page says so.

## Updates

The shell's `updater` module checks the release host for a newer version and, when the user asks,
installs it and restarts, on every platform; see [updates](updates.md).
