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
  platform/      helpers several backends share (pactl, synthetic keys…)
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
| dictation | types the text | types it with `xdotool`, `wtype` or `ydotool`, else copies it |
| transcript | records the default output in loopback (WASAPI, through cpal) | records the default sink through PipeWire, in-process (cpal's PipeWire host; microphones and speakers stay on ALSA) |
| tts (read aloud), spelling | copies the selection (Ctrl+C), then puts the clipboard back | reads the primary selection |
| spelling's correction | types it over the selection | pastes it over the selection, as dictation does |
| paste from the popup | `SendInput` | the same tools |
| palette | the shell's Applications folder (Start menu apps), PowerShell, `shutdown.exe` and the power API | desktop entries, the first terminal found, logind and the session manager |
| overview | nothing of its own: it reads the other widgets' services (media, volume, clipboard, stats, privacy, the cockpit) and the shared timer; the window is placed over its screen with `SetWindowPos` | the same, placed through the X server |
| zones | the foreground window, its frame from the DWM, `SetWindowPos` | EWMH through the X server; on GNOME's Wayland, AiN's GNOME Shell extension over D-Bus |
| clipboard, stats, capture | both platforms | |

AiN targets Windows and Linux (x64) only.

Zones follow the pointer on a paced worker (`worker::spawn_paced`): every 15 ms while a window
is pressed, every 45 ms otherwise, not at all when dragging is off. The drag itself is a state
machine (`zones/drag.rs`) fed a `Desktop` trait, tested against a fake one; the geometry
(`zones/layout.rs`) is plain functions. The worker only says what the overlay shows
(`OverlayChanged`): the app's overlay window (`surfaces/zones.rs`) draws what it is sent, and
during a drag it is shown without taking the focus from the window being dragged.

GNOME on Wayland lets no app see the pointer or move another's windows, so zones ship a small GNOME
Shell extension (`zones/gnome/`, written to the user's extensions folder from **Settings → Zones**):
it exposes `dev.satcom.AiN.Zones` on the session bus, says when a window is being moved, and moves
windows where it is asked. `zones/gnome.rs` is the `Desktop` that talks to it, and replaces an
installed copy that is older than the build.

The speech features (dictation, read aloud, conversation) link heavy native libraries; they sit
behind the core's `speech` cargo feature, on by default.

Transcript runs on dictation's speech model (`common::speech::models`: one source → chunker →
recognizer pipeline shared with dictation), or on its own provider choice, and sends 8 s chunks,
skipping silent ones. Spelling's own engine is a language model (llama.cpp, linked statically) with
Hunspell dictionaries as its fallback; the model is downloaded on request, the dictionaries are
compiled in from `crates/ain-core/dictionaries/`. Both sit behind the `speech` feature too.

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

### Widgets

A widget is a GPUI view (its tab) that can also speak on the folded pill (`glance`), act once per
second (`tick`) and tint the island (`ambient`): the `Widget` trait in `widget.rs`. Its `Meta`
says what the island and Settings need before it is set up: id, label, icon, whether it has a
glance and a tab, its options (`options.rs`: Settings draws a control for each) and its commands
(actions on global shortcuts).

The island sets up the widgets the layout places, calls their `tick` on each beat, asks the glance
spots' widgets in priority order (the first with something to say wins), and redraws at once when
a widget notifies between beats.

## Notifications

`ain_core::notifications` is the notification center: features post with `notify`, the hooks run
(`run_hooks`), then the user's rules (`fate`: do not disturb, its daily hours, muted sources)
decide whether one shows or only goes to the history (50 kept). `Display` holds what the center
says to show and for how long, in the format picked in Settings → Notifications; the app's
`notices.rs` keeps the one stage every window draws from:

- **in the pill**: it widens to show one at a time; a dot left of the glances ripples while some
  are newly unseen, and the Notifications tab lists the history;
- **bubbles**, under or beside the pill (`island/bubbles.rs`): the island's window has room for
  them, and their rectangles join the pill's input region (`Native::set_extra`);
- **toasts**, in a corner of the screen: their own window (`surfaces/toasts.rs`), which never takes
  the focus. It is placed in the work area with `ain_core::toasts::place` (above the taskbar or
  GNOME's top bar; a layer on Wayland desktops that have layer-shell, placed through XWayland on
  GNOME), and only its cards take the pointer.

While the island is open, its window's free sides hold the wings (`island/wings.rs`): the month's
calendar and the latest notifications, each on a dark see-through card. They come out 140 ms after it starts to
open, as springs (`motion::present`), and take the pointer only where they hold a button. Their
text is white and the card's opacity follows the wallpaper: `wallpaper.rs` reads the picture's file
off the main thread (Windows' `SPI_GETDESKWALLPAPER`, GNOME's `picture-uri`) and measures the two
bands the wings sit over; the brighter they are, the darker the card, with a fixed one where that
isn't known.

Bubbles and toasts share the card in `notices.rs`: the pill's colors and curve, a Close column a
sixth of the card wide, actions beside it, and a timer that waits under the pointer.

## The overview

`surfaces/overview/` is a full-screen, see-through window on the screen under the pointer (made
each time, closed rather than hidden). It holds no state of its own beyond what it shows: `Host`
follows the same events the widgets follow (`TrackChanged`, `OutputChanged`, `UsageChanged`,
`ViewChanged`…) and reads the services once a second for the rest. The countdown is the one
exception, since two views must drive one timer: `widgets::timer::clock` is the shared
`Entity<Clock>` both the timer's tab and the overview show.

- `model.rs` holds what can be said without a window (which panels, on which side, how tall, how a
  rate or a typed duration reads) and is where the tests are;
- `motion.rs` holds the springs. Everything moves with GPUI's `with_spring`, which keeps a spring's
  speed when its target changes, so a panel hidden while still arriving turns back without a jump.
  The system's reduced-motion setting (`motion::prefers_reduced_motion`, applied at start) and the
  widget's **Animate** option make GPUI draw every spring's end state instead;
- `panels.rs` draws the bar and the columns. Each panel is one frame around a body whose height is
  known in advance, which is what lets its slot in the column glide open and shut. Every control
  has a `FocusHandle` of its own (`Handles`): only an explicit handle can be a tab stop and show
  the `focus_visible` ring, and none is made while a dialog is up, so Tab stays in the dialog;
- `chat.rs` holds the middle: the agent's chat, drawn by `Host` from the cockpit's `View` (the
  popup and the pill show the same conversation). The conversation is a scrolling list that follows
  what is new only while it is read from its end (`model::at_end`); the agent's answers are
  Markdown (`TextView`, selectable), a request for a yes is a card among them, and the field is a
  `TextareaState` that grows with what is typed and sends on Enter. The field has the keyboard
  only when asked (<kbd>C</kbd>, a click, the agent panel's button), and the overview's letter keys
  are text while it does; Esc gives the keyboard back before it closes anything. Where the columns
  leave under 380 px (`model::chat_width`) there is no chat and the agent panel opens the popup;
- `slash.rs` is the chat's commands and extensions sheet, and `ain-core`'s `cockpit/discover.rs`
  what feeds them, in two ways that need no update when a harness changes. The running harness
  lists its commands itself (ACP's `available_commands_update`: the whole list each time, skills and
  MCP prompts among them): the transcript keeps the last list past the session, as `View::commands`,
  and the chat offers it as it is. Before it has started, and for what only its files know, `discover`
  reads the harness's own folders (commands, skills, plugins it has installed and enabled, MCP
  servers in its config), each call afresh, from a table of where each harness keeps them. A command
  is given by sending `/name args` as the prompt, which is all ACP asks. The chat reads the files
  again every few seconds while it is up and when a slash is typed, off the main thread, and redraws
  only when the result changed;
- `sessions.rs` is the agents and conversations sheet, over `ain-core`'s `cockpit/conversations.rs`:
  every conversation is handed to a `Keeper` thread as it changes (the last of a burst, after 0.9 s)
  and kept as one JSON file under `data/cockpit/conversations/`, written whole and renamed over
  the old, with an index made again from the files if it is lost. A conversation is known by its
  first session's id and outlives the sessions: a session that idles away or fails leaves the
  transcript in place and `drive` takes the held session up again at the next prompt (ACP
  `session/resume`, else `session/load` with the replay not shown twice, else a new session and a
  note in the conversation). The last one is restored when the app starts. Choosing another harness
  saves the choice, which resets the cockpit (`Input::Reset`); opening a kept conversation saves its
  harness, then asks to show it (`Input::Open`), in that order; a change of policy or MCP list only
  restarts the process (`Input::Restart`) and keeps the conversation;
- `rails.rs` draws the rail of conversations on the chat's left, and the rows it shares with the
  dropdown that replaces it where there is no room (`sessions.rs`); Alt+Up and Alt+Down step
  through the conversations from anywhere in the overview. `model::chat_layout` places everything:
  the chat is centred between the columns, as wide as 840 px, giving up width down to 600 px rather
  than lose a rail of 220–280 px, and `chat_height` makes it a page of that width, centred in the
  height it doesn't use. The agent is chosen in a dropdown under the header's badge, and the agent's
  panel in the column offers nothing the chat already does;
- `dialogs.rs` holds the dialogs that come over the chat: the history and the new timer are views
  that say how they ended (`Done`), and, where the chat has no room, the agent's request is drawn
  by `Host` from the cockpit's view.

## Adding a feature

1. **Core** (if it reads the OS): add `crates/ain-core/src/features/<id>.rs` (or a folder), with a
   handle type whose methods read and control it, events for what changes by itself, and an
   `init(core)` that `ain_core::start` calls. OS-specific code goes behind a trait, as above.
2. **Widget**: add `crates/ain/src/widgets/<id>.rs` with its `META` and a view implementing
   `Widget`; register it in `widgets/mod.rs` and in `widget::CATALOGUE`, and place it in
   `config::default_layout()` if it should show by default. Where it lives is declared in `META`:
   `glance` and `tab` for the pill, `overview: Some("<panel id>")` for a panel in the overview, any
   mix of them (a tool with none of the three has only its commands). A test keeps the overview's
   panels and the widgets that declare them in step; Settings → Widgets says where each one shows
   and switches its overview panel. A widget draws its own panel by implementing `Widget::panel`
   (the body, from its own state; the overview supplies the frame): the island and the overview
   share one set-up widget (`widget::instance`), and `panel::PanelCx` hands it the look and the
   focus handles of its controls. Stats, Mic & camera, Clock, Notifications, Timer, Agent and
   Transcript do so; the panels of the others are still drawn by `surfaces/overview/panels.rs`, which asks the widget
   first. What only the overview can do, such as a dialog, a panel asks for with `panel::wish`
   (a `Wish`); the overview grants it if it is up. A widget that notifies often (the transcript's
   level) redraws the overview at most five times a second.
3. **Tests**: logic in plain functions beside the code, under `#[cfg(test)]`.

## Third-party plugins

Suspended: the web-based plugin API (JavaScript files drawing in the island's page) went away with
the web frontend, and AiN ships its built-in widgets only. When plugins come back they declare the
same surfaces a built-in widget does (the pill, the overview, or both), so that is the contract
to keep stable. A panel is drawn by the widget that gives it (`Widget::panel`) where that has been
done, and by `surfaces/overview/panels.rs` otherwise.
