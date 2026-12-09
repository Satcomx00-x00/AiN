# Architecture

AiN is a native Rust app in two crates:

| | Crate | What it holds |
| --- | --- | --- |
| **core**: what AiN does without a window | [`crates/ain-core`](../crates/ain-core) | the features' OS backends, the settings file, secrets, AI providers, screen captures |
| **app**: what you see | [`crates/ain`](../crates/ain) | the island, its widgets, the Settings window, the tray icon and global shortcuts, drawn with [GPUI](https://www.gpui.rs/) through [GPUI Kit](https://gpui-kit.com/) |

The core knows nothing of GPUI and has no window: it can be driven by tests as it is. The app
draws over it and never talks to the OS for a feature's sake; the only OS code it has is the
island's own window (`island/native.rs`).

## The core

`ain_core::start(paths)` starts everything and returns the `Services`: one handle per feature,
whose methods read and control it.

```text
crates/ain-core/src/
  core.rs        Core: the app's folders, shared state, and the events features broadcast
  settings.rs    settings.json: read, saved atomically, broadcast on change; launch at login
  secrets.rs     API keys and tokens, in the system's credential store
  providers/     AI providers (OpenAI-compatible servers) the speech features may use
  capture.rs     screen captures, and saving them as PNG
  popup/         what a shortcut command is; pasting into the app that had the focus
  features/      one module per feature (see below)
  platform/      helpers several backends share (pactl, synthetic keys, Core Audio…)
```

A feature that changes by itself broadcasts an event (`TrackChanged`, `OutputChanged`,
`PhaseChanged`…): `core.listen` calls back on the emitting thread, `core.watch` gives a channel a
window can await. Settings are kept as the JSON that was saved: each reader takes what it knows
and falls back to its defaults, so a file from any version still loads.

### Platform backends

A feature that reads the OS keeps its OS code beside it, behind a small trait:

```text
features/volume/
  mod.rs      types, the Volume handle, the Backend trait, and the worker loop (all platforms)
  mixer.rs    logic every backend shares
  windows.rs  Core Audio
  linux.rs    PipeWire/PulseAudio, through pactl
  macos.rs    Core Audio
```

`open()` picks the backend for the platform it was built for, or returns `None` where there is
none: the feature then reports "unsupported" (or nothing) instead of failing. The worker loop
(`Shared::poll`) is plain code tested against a fake backend, so recovering when a device
disappears is tested on every platform.

| Feature | Windows | Linux | macOS |
| --- | --- | --- | --- |
| media | Media transport controls | MPRIS (D-Bus) | Spotify and Music, scripted through `osascript` |
| volume | Core Audio | PipeWire/PulseAudio (`pactl`) | Core Audio (output devices; macOS has no per-app volume) |
| privacy | Capability Access Manager | recording streams (`pactl`) and open `/dev/video*` | Core Audio's process list (macOS 14+) and Core Media IO (camera on or off) |
| dictation | types the text | types it with `xdotool`, `wtype` or `ydotool`, else copies it | types it once Accessibility is allowed, else copies it |
| tts (read aloud) | copies the selection (Ctrl+C), then puts the clipboard back | reads the primary selection | copies the selection (Cmd+C) once Accessibility is allowed, then puts the clipboard back |
| paste from the popup | `SendInput` | the same tools | Cmd+V, once Accessibility is allowed |
| clipboard, stats, capture | all platforms | | |

The speech features (dictation, read aloud, conversation) link heavy native libraries; they sit
behind the core's `speech` cargo feature, on by default.

## The app

```text
crates/ain/src/
  main.rs        starts the core, then the island, the tray icon and the shortcuts
  app.rs         the Ain global (services, settings, colors); saving settings; quitting
  config.rs      the settings as the app uses them, parsed from the saved JSON
  island/        the island's view, and its window on each platform (native.rs)
  widget.rs      what a widget is, and the catalogue of them
  widgets/       one file per widget
  settings/      the Settings window, one file per section
  greeting.rs    startup animations
  shortcuts.rs   global shortcuts for the widgets' commands
  tray.rs        the tray icon
  ui.rs, draw.rs, motion.rs, theme.rs, geometry.rs, options.rs   shared building blocks
```

### The island's window

One transparent, undecorated window sits at the top center of the screen, above everything. It
never takes the focus and never moves or resizes: the island folds and unfolds *inside* it, and
only the part where the pill is drawn takes the pointer. How that is done depends on the system:

| System | Above other windows | Clicks pass outside the pill |
| --- | --- | --- |
| Windows | a topmost tool window | the cursor is watched; the window turns click-through when it is off the pill |
| Linux, Wayland with layer-shell (KDE, Sway, Hyprland…) | a layer-shell surface on the overlay layer | the surface's input region |
| Linux, GNOME | GNOME has no layer-shell: the app runs through XWayland there, as an unmanaged X11 window | the X11 input shape |
| Linux, X11 | an unmanaged window | the X11 input shape |
| macOS | a pop-up window | not yet: the whole window takes the pointer |

### Widgets

A widget is a GPUI view (its tab) that can also speak on the folded pill (`glance`), act once per
second (`tick`) and tint the island (`ambient`): the `Widget` trait in `widget.rs`. Its `Meta`
says what the island and Settings need before it is set up: id, label, icon, whether it has a
glance and a tab, its options (`options.rs`: Settings draws a control for each) and its commands
(actions on global shortcuts).

The island sets up the widgets the layout places, calls their `tick` on each beat, asks the glance
spots' widgets in priority order (the first with something to say wins), and redraws at once when
a widget notifies between beats.

## Adding a feature

1. **Core** (if it reads the OS): add `crates/ain-core/src/features/<id>.rs` (or a folder), with a
   handle type whose methods read and control it, events for what changes by itself, and an
   `init(core)` that `ain_core::start` calls. OS-specific code goes behind a trait, as above.
2. **Widget**: add `crates/ain/src/widgets/<id>.rs` with its `META` and a view implementing
   `Widget`; register it in `widgets/mod.rs` and in `widget::CATALOGUE`, and place it in
   `config::default_layout()` if it should show by default.
3. **Tests**: logic in plain functions beside the code, under `#[cfg(test)]`.

## Third-party plugins

The web-based plugin API (JavaScript files drawing in the island's page) went away with the web
frontend. A native plugin API is planned; until then AiN ships its built-in widgets only.
