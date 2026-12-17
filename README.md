<div align="center">

# AiN

**All I Needed** — a dynamic-island style widget bar for the desktop.

A small pill sits at the top of your screen. Hover it and it unfolds into tabs for music, volume,
system stats, clipboard history and more, then folds back when you leave.

[![CI](https://github.com/Satcomx00-x00/AiN/actions/workflows/ci.yml/badge.svg)](https://github.com/Satcomx00-x00/AiN/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Satcomx00-x00/AiN?include_prereleases&sort=semver)](https://github.com/Satcomx00-x00/AiN/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-native-DEA584?logo=rust&logoColor=white)
![GPUI](https://img.shields.io/badge/UI-GPUI-7C3AED)

<img src="img/now-playing.png" alt="The island unfolded on the Now playing tab" width="720">

</div>

## Contents

- [Showcase](#showcase)
- [Features](#features)
- [Shortcuts](#shortcuts)
- [Install](#install)
- [Development](#development)
- [Project layout](#project-layout)
- [Contributing](#contributing)
- [CI and releases](#ci-and-releases)
- [License](#license)

## Showcase

### The pill

Folded, the island is a pill showing widgets on each side. You place them by dragging them onto a live
preview in **Settings → Pill**, where each one's icon and content are set too,
and its [style and size](#the-island) in **Settings → Appearance**.

<p align="center"><img src="img/pill.png" alt="The folded pill showing the time and CPU load" width="460"></p>

Five styles, here with music playing:

| Pill | Solo |
| :---: | :---: |
| <img src="img/style-pill.png" alt="The Pill style: the time on the left, the track on the right"> | <img src="img/style-solo.png" alt="The Solo style: only the track, in the middle"> |
| **Stub** | **Sliver** |
| <img src="img/style-stub.png" alt="The Stub style: a small tab with the music bars"> | <img src="img/style-sliver.png" alt="The Sliver style: a thin strip with a glowing line"> |

The fifth, Hidden, is the Pill kept out of sight until the cursor rests at the top center of the screen.

Three sizes, for every style:

| Low profile | Normal | Large |
| :---: | :---: | :---: |
| <img src="img/size-low.png" alt="The pill at the low profile size"> | <img src="img/size-normal.png" alt="The pill at the normal size"> | <img src="img/size-large.png" alt="The pill at the large size"> |

When it starts, the island greets you with a short animation (Hello, here):

<p align="center"><img src="img/startup-hello.png" alt="The Hello startup animation: a little face in the pill" width="460"></p>

### Tabs

Hover the pill to open it. Each widget has its own tab.

| Now playing | Volume mixer |
| :---: | :---: |
| <img src="img/now-playing.png" alt="Now playing tab with album art and controls"> | <img src="img/volume.png" alt="Volume tab with per-device sliders"> |
| **System stats** | **Mic & camera** |
| <img src="img/stats.png" alt="Stats tab with CPU, RAM and network graph"> | <img src="img/privacy.png" alt="Privacy tab listing apps using the microphone"> |
| **Clipboard** | |
| <img src="img/clipboard.png" alt="Clipboard tab with recent copies"> | |

### Multi-tool

Global shortcuts work even while the island is folded.

| Clipboard picker (<kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>B</kbd>) | Screenshot editor (<kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>S</kbd>) |
| :---: | :---: |
| <img src="img/clipboard-picker.png" alt="Searchable clipboard history picker"> | <img src="img/screenshot-editor.png" alt="Screenshot editor with pen, shapes and colour toolbar"> |
| **Command palette** (<kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>Space</kbd>) | **Zones** (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Win</kbd>+<kbd>Z</kbd>, or drag with <kbd>Shift</kbd>) |
| <img src="img/palette.png" alt="Command palette listing apps, a command and a web search for what was typed"> | <img src="img/zones-picker.png" alt="Zone picker: three numbered zones of a priority grid over the screen"> |

### Settings

Changes apply immediately and are saved automatically.

| General | Pill |
| :---: | :---: |
| <img src="img/settings-general.png" alt="General settings: launch at login, hover delays"> | <img src="img/settings-pill.png" alt="Pill settings: a live preview of the pill to drag widgets onto, and the selected widget's settings"> |
| **Shortcuts** | **Widgets** |
| <img src="img/settings-shortcuts.png" alt="Shortcut settings with rebindable keys"> | <img src="img/settings-widgets.png" alt="Per-widget options"> |
| **Appearance** | |
| <img src="img/settings-appearance.png" alt="Appearance settings: pill style and size, startup animation, colors, width and corner curve"> | |

## Features

Everything below is **built in**: it comes with the app, nothing to install.

✅ works · ⚠️ works, with the limit noted · — doesn't apply

### The island

| Feature | What it does | Windows | Linux |
| --- | --- | :---: | :---: |
| **The pill** | Sits at the top center of the screen, above other windows and on every workspace | ✅ | ✅ X11<br>⚠️ Wayland: pinned to the top on compositors with layer-shell (KDE, Sway, Hyprland…); on GNOME, through XWayland, just below the top bar |
| **Hover to open** | Unfolds into one tab per widget, folds back when the pointer leaves; the delays are adjustable | ✅ | ✅ |
| **Live activities** | Music, a volume change or a dictation widens the pill for a moment, with a bounce | ✅ | ✅ |
| **Notch** | On a MacBook with a notch, the pill wraps around it, with a glance on each side | — | — |
| **Pill styles** | **Pill** (a glance at each end), **Solo** (one glance in the middle), **Stub** (a small tab with one mark), **Sliver** (a thin strip without text), **Hidden** (shows only while the cursor rests at the top center) | ✅ | ✅ X11<br>⚠️ Wayland: Hidden stays shown, the compositor doesn't tell where the cursor is |
| **Pill sizes** | Low profile (20 px), normal (32 px) or large (44 px), for every style; text, icons and corners ease to the new size live | ✅ | ✅ |
| **Startup animations** | Hello, Boing, Sparkle or Typewriter when the island starts, or none; a Play button to preview; skipped when the system asks for reduced motion | ✅ | ✅ |
| **Themes and colors** | 54 themes (AiN, Dracula, Nord, Tokyo Night, Gruvbox, Solarized…), your own pill and accent colors, the pill's width and corner curve | ✅ | ✅ |
| **Pill layout** | Drag widgets onto a live preview of the pill: each side in priority order, one to four side by side, each with its icon or kept while idle, and the order of the tabs | ✅ | ✅ |
| **Settings** | A settings window; changes apply at once and are saved automatically | ✅ | ✅ |
| **Tray icon** | Opens the settings, quits the app | ✅ | ⚠️ needs a tray that supports AppIndicator (GNOME: the AppIndicator extension) |
| **Launch at login** | Starts the island when you sign in | ✅ | ✅ |

### Widgets

Each widget can show on the pill, in its own tab, or both.

| Widget | What it does | Windows | Linux |
| --- | --- | :---: | :---: |
| **Clock** | The time on the pill; its tab shows a counter-style clock with the date and week number. 12h, 24h or the system format | ✅ | ✅ |
| **Timer** | A countdown with presets, shown on the pill while it runs; asks for attention when it ends | ✅ | ✅ |
| **Stats** | CPU, memory and network usage, with a live load graph on the pill | ✅ | ✅ |
| **Now playing** | What plays, with its cover art, seek and playback controls | ✅ any app using the system media controls | ✅ MPRIS players (Spotify, Firefox, Chromium, VLC, mpv…) |
| **Volume** | A mixer for your outputs and apps; pin the ones you want. A pop-up shows on the pill when the volume changes | ✅ outputs and apps, with a level meter | ⚠️ outputs and apps, no level meter |
| **Mic & camera** | Which apps use the microphone (orange) or the camera (green) right now | ✅ | ✅ your own apps |
| **Clipboard** | Your recently copied text, one click to copy it again; kept in memory only, never written to disk | ✅ | ✅ |
| **Dictation** | Speak, and the words are typed where your cursor is. Recognized on your computer by one of 7 models you download once (Parakeet, Whisper, SenseVoice, Moonshine) | ✅ | ✅ pasted through the desktop's Remote Desktop portal (asks once), any keyboard layout; or `xdotool`, `wtype`, `ydotool` |
| **Transcript** | Writes down what your computer plays (a video, a call, a chat app) as it is heard, with the time of each line; copy it in one click. Recognized by dictation's speech model on your computer, or by one of your AI providers | ✅ | ⚠️ PipeWire (the default on Fedora and Ubuntu); nothing to install |
| **Read aloud** | Select text in any app, press the shortcut, and it is read out loud. Spoken on your computer by one of 6 voice models you download once (Kokoro, Kitten, Piper in English, French, German and Spanish), with a choice of voice and speed | ✅ | ✅ |
| **Spelling** | Select French or English text in any app, press the shortcut, and its mistakes are corrected in place. On your computer, a small language model you download once (Qwen2.5, 1.5B or 0.5B, run by llama.cpp) fixes spelling and grammar, and the Hunspell dictionaries built into the app take over when it can't; or one of your AI providers' chat models | ✅ | ⚠️ typing needs `xdotool` (X11), `wtype` or `ydotool` (Wayland) |
| **Conversation** | Talk with NVIDIA [PersonaPlex](https://github.com/NVIDIA/personaplex), a full-duplex speech-to-speech model: it listens while it speaks, so you can interrupt it. Pick one of its 18 voices and the persona it plays. The model runs on this computer, where the app installs PersonaPlex (with [uv](https://docs.astral.sh/uv/)), starts its server when you talk and stops it once unused (an NVIDIA GPU with 24 GB, or less with CPU offload; a Hugging Face token for its weights), or on a server behind one of your AI providers, which brings its token | ✅ | ✅ |

Where typing isn't allowed, dictated text is copied for you to paste (see [permissions](#permissions-and-helper-tools)).

### Shortcut tools

Global shortcuts open these even while the island is folded. You can rebind them in **Settings → Shortcuts**.

| Tool | What it does | Windows | Linux |
| --- | --- | :---: | :---: |
| **Clipboard picker** | Search your clipboard history, pick with the arrows or <kbd>Alt</kbd>+<kbd>1</kbd>…<kbd>9</kbd>, and it is pasted into the app you were in | ✅ | ⚠️ pasting needs `xdotool`, `wtype` or `ydotool` |
| **Screenshot editor** | Freezes the screen; select an area, draw on it (pen, marker, rectangle, ellipse, colors, sizes, undo), then copy or save it as a PNG | ✅ | ✅ |
| **Dictation** | Starts and stops dictating | ✅ | ✅ |
| **Transcript** | Starts and stops writing down the computer's sound | ✅ | ✅ |
| **Read aloud** | Reads the selected text, or stops reading | ✅ | ✅ |
| **Spelling** | Corrects the selected text | ✅ | ✅ |
| **Conversation** | Starts or ends a conversation with PersonaPlex | ✅ | ✅ |
| **Command palette** | One search for your apps, files, the app's own commands and system actions (lock, sleep, sign out, restart, shut down, empty the trash), with a calculator; `>` runs a command line in a terminal, `?` searches the web, a typed path browses its folder. What you pick often comes first | ✅ apps from the Start menu (desktop and Store) | ✅ apps from desktop entries (Flatpak and Snap too) |
| **Overview** | Every widget over the whole screen at once, on the screen under the pointer, like a game bar: music and volume, the clipboard, a **Do now** list of the screenshot, zone, dictation and read-aloud commands with the keys that run them (a click runs one, the overview leaving first so it finds the screen), the notifications gathered by app (a row does what its newest notification offers, the cross takes the app's away, **Clear** all of them), a **Today** calendar (the month with its week numbers, arrows to move by a month, in the language and first day of the week of the system), the agent, **what the computer just heard** (the transcript's last two lines, a click copies one, and a button starts or stops the listening; it is there only while it listens or has heard something), the countdown as a **focus** (a ring, Start/Pause, +5 min, Reset, and two switches: quiet notifications while it runs, and pause the music when it starts; **Settings → Timer** has both), the machine's load, who uses the microphone, and, while a newer version is out, an **Update** panel (the release's notes, **Install and restart**, or **Later** to put that version off until the next). Panels run down the two sides and the middle holds the **agent's chat**: what you asked and what it answers (as Markdown you can select and copy), its tool calls and plan, and its requests for a yes as a card to allow or refuse in place; Enter sends, Shift+Enter starts a line, <kbd>C</kbd> puts the keyboard in the field, and a microphone button talks to it. Typing `/` lists the commands and skills of the agent in use (Claude Code, Codex, OpenCode, Gemini CLI…), with what each takes; the extensions button lists them with the MCP servers it is set up with. Nothing of this is built into AiN: the agent lists its own commands as they change, and its command, skill and MCP files are read again every few seconds, so a new command, skill or harness version shows up without updating or restarting anything. Conversations are kept on this computer (**Settings → Cockpit → Keep conversations**): the last one comes back after a restart, after the agent fails and after its session idles away, and goes on with the session the harness still has (or a new one that says so). A badge at the top of the chat says which agent is in use, and is where another one is chosen (Claude Code, Codex, OpenCode, Gemini CLI, with how to install one that isn't): a new chat starts with it. The conversations are in a rail on the chat's left, where the screen has the room for it (otherwise under the conversation's title): a click, or <kbd>Alt</kbd>+<kbd>↑</kbd> and <kbd>Alt</kbd>+<kbd>↓</kbd>, takes one up again in its own agent, and a button forgets it. The commands, skills and MCP servers of the agent are one button away, and the agent's panel in the column only says how things stand while the chat is up. Dialogs (the whole clipboard history, a new timer) come over it. Hide the panels you don't want from the bar; <kbd>Tab</kbd> and <kbd>Shift</kbd>+<kbd>Tab</kbd> walk the controls, <kbd>/</kbd> opens the palette, <kbd>Esc</kbd> or the shortcut again takes it away. Panels glide in and out, unless the system or **Settings → Overview** asks for less motion | ✅ | ✅ |
| **Island wings** | While the island is open, the room on each side of it holds a widget on a dark, see-through card: the month's calendar (ISO week numbers where weeks start on Monday, today marked) on the left, the latest notifications with a button to clear them on the right. The text is white; the card is a little lighter over a dark wallpaper than over a bright one, measured from the wallpaper's file (or always the same, or none, in **Settings → Island wings**). Each can be turned off in **Settings → Island wings** | ✅ | ✅ GNOME (the wallpaper's brightness is read from its settings) |
| **Zones** | Snap windows into a layout of zones (priority grid, columns, rows, grid, focus) on every screen: drag a window with <kbd>Shift</kbd> held (<kbd>Ctrl</kbd> too to span zones), pick a zone by its number, or send a window to the next or previous zone, on to the next screen | ✅ | ✅ X11<br>⚠️ GNOME on Wayland: with AiN's GNOME Shell helper, installed from **Settings → Zones**, running after you log in again<br>⚠️ other Wayland desktops (KDE, Sway…): not yet, they let no app move another's windows |

On Wayland, the shortcuts go through the desktop's shortcuts portal (GNOME 48+, so Fedora 42+; KDE Plasma; Hyprland): the
desktop asks once to allow them, then keeps them in its own keyboard settings, where you change them. Desktops without it
(Sway…) run the island and its tabs, not the shortcuts.

### Plugins

Third-party plugins and the plugin store are suspended for now: the native app ships its built-in widgets only.

## Shortcuts

| Action | Default |
| --- | --- |
| Clipboard history picker | <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>B</kbd> |
| Annotate a screenshot | <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>S</kbd> |
| Start or stop dictation | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>D</kbd> |
| Start or stop transcribing the computer's sound | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>H</kbd> |
| Command palette | <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>Space</kbd> |
| Overview | <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>O</kbd> |
| Snap to a zone | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Win</kbd>+<kbd>Z</kbd> |
| Move to the next or previous zone | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Win</kbd>+<kbd>→</kbd> / <kbd>←</kbd> |
| Read the selected text aloud, or stop | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>R</kbd> |
| Start or end a conversation with PersonaPlex | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>T</kbd> |

You can rebind them all in **Settings → Shortcuts**. On Windows, <kbd>Win</kbd> + a single letter is reserved by the
OS, so add <kbd>Shift</kbd> or <kbd>Alt</kbd>. On Linux, <kbd>Win</kbd> is the Super key.
On Wayland, the desktop's shortcuts portal binds them, [as above](#shortcut-tools).

## Install

Every build is x64. Pick one way to install:

| Way | Windows | Linux |
| --- | --- | --- |
| [Releases](https://github.com/Satcomx00-x00/AiN/releases) | NSIS `-setup.exe` (per-user, no admin) | `.deb`, `.rpm`, `.AppImage` |
| npm / bun ([details](npm/README.md)) | `@satcomx00/ain` | `@satcomx00/ain` (AppImage), or `@satcomx00/ain-fedora43` / `-fedora44` |

```sh
bun i -g @satcomx00/ain   # or: npm i -g @satcomx00/ain
ain                       # starts it
```

Installed from Releases, AiN updates itself; installed with npm or bun, `bun update -g @satcomx00/ain` updates it, and
`ain uninstall` removes it (add `--purge` to also delete its settings and speech models). Keep a single copy: `ain`
refuses to start when an installer already put AiN on the machine.

> [!NOTE]
> The binaries are not signed yet, so Windows SmartScreen will show a warning on first launch
> of a downloaded installer (npm and bun installs don't get this warning).

### What each install needs

| Install | Needs |
| --- | --- |
| Windows (any) | Windows 10 or 11 x64 |
| `.deb` | Ubuntu 24.04+ or Debian 13+ (built on Ubuntu 24.04), installed with `apt install ./<file>.deb` |
| `.rpm` | Fedora 40+ or another rpm distro of the same age. `dnf install ./ain-*.rpm` pulls the libraries the app links (ALSA, PipeWire, xkbcommon, Vulkan, fontconfig…) |
| `.AppImage`, `@satcomx00/ain-linux-x64` | Any distro with glibc 2.39+ (Ubuntu 24.04, Fedora 40, Debian 13 or newer), a Vulkan driver, and FUSE 2 (`libfuse2t64` on Ubuntu/Debian, `fuse-libs` on Fedora) |
| `@satcomx00/ain-fedora43`, `@satcomx00/ain-fedora44` | That Fedora release. A Workstation install has the libraries the app links; on a minimal one: `sudo dnf install alsa-lib pipewire-libs libxkbcommon-x11 libxcb libwayland-client vulkan-loader fontconfig freetype` |
| npm / bun (all) | Node.js 18+ or Bun, for the `ain` command |

On Linux, the tray icon needs a tray: GNOME shows it only with the
[AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/) (on by default on Ubuntu).
What dictation, the clipboard picker and read aloud need on top is [below](#permissions-and-helper-tools).

> [!IMPORTANT]
> Up to v0.1.2 the app was called **widget**. AiN installs as a new app: quit the old one, start AiN once (it brings
> over your settings, downloaded speech models and launch-at-login choice), then uninstall **widget**.

### Permissions and helper tools

Typing dictated text and pasting from the clipboard picker press keys in another app, which Linux only allows in
some conditions. When they can't, the text stays on the clipboard for you to paste. Read aloud and spelling copy the
selection on Windows (then puts back the text you had copied); on Linux it reads the primary selection,
with no keys pressed.

| OS | What it needs |
| --- | --- |
| Linux | Dictation pastes its text (so AZERTY and other layouts come out right) by pressing Ctrl+V through the desktop's Remote Desktop portal (GNOME, KDE): nothing to install, the desktop asks once and remembers. Pick **Typing keys** in Dictation's settings to type instead. |
| Linux, X11 | [`xdotool`](https://github.com/jordansissel/xdotool) (else the portal) |
| Linux, Wayland | The portal, [`wtype`](https://github.com/atx/wtype) (wlroots compositors, KDE), or [`ydotool`](https://github.com/ReimuNotMoe/ydotool) with its daemon running and its socket open to you (any compositor, GNOME included; Fedora's `ydotool.service` keeps its socket root-only in `/tmp`, where the client doesn't look: run `ydotoold --socket-path=$XDG_RUNTIME_DIR/.ydotool_socket --socket-own=$(id -u):$(id -g)` instead) |

## Closed networks and offline machines

See [docs/offline.md](docs/offline.md): servers with a self-signed or internal certificate, and models without internet.

## Development

AiN is a native Rust app drawn with [GPUI](https://www.gpui.rs/) through [GPUI Kit](https://gpui-kit.com/), in a Cargo
workspace at the repository root.

Requirements: Rust (the version and components in `rust-toolchain.toml`, which `rustup` installs by itself), CMake and
a C++ compiler (libopus and llama.cpp are built from source), clang (for the bindings to llama.cpp), and on Linux the
system libraries in `.github/scripts/linux-deps.sh` (Debian/Ubuntu) or `.github/scripts/fedora-deps.sh` (Fedora).
[Bun](https://bun.sh) 1.3+ is only for the repository's tooling: commitlint, the VM tests, the npm packages.

On Fedora, the system libraries to build the app are:

```sh
sudo dnf install gcc-c++ cmake pkgconf-pkg-config clang clang-devel openssl-devel \
    alsa-lib-devel dbus-devel pipewire-devel wayland-devel mesa-libgbm-devel mesa-libEGL-devel \
    libxcb-devel libXrandr-devel libX11-devel libX11-xcb libxkbcommon-devel libxkbcommon-x11-devel \
    fontconfig-devel freetype-devel vulkan-loader-devel file patchelf
```

`fedora-deps.sh` installs these plus what CI needs to package the `.rpm` and launch-check it (`rpm-build`, Xvfb, …);
keep the two in step.

The build needs no network beyond the crate registry (crates.io): sherpa-onnx's prebuilt libraries for Linux x64 are
in the repository, in `vendor/sherpa-onnx`, where its build script reads them (`SHERPA_ONNX_ARCHIVE_DIR` in
`.cargo/config.toml`). Windows' archive is over GitHub's 100 MB file limit: put it in that folder before building
(`bun scripts/sherpa-onnx-windows.ts`, or `.github/scripts/sherpa-onnx-windows.sh` from Git Bash, fetches it and checks
it against `SHA256SUMS`; `make` does it for you).

```sh
cargo run -p ain                                    # run the app (or: make)
cargo test --workspace                              # every test
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
cargo packager --release                            # installers, from crates/ain (needs cargo-packager)
```

`make` wraps these (`make run`, `make release`, `make test`, `make check`): see the [`Makefile`](Makefile).

To try a build beside an installed AiN without touching its settings, run `make try` (it sets the
first two variables below; any other can be added to the command, e.g. `make try AIN_TRY_TAB=clock`):

| Variable | What it does |
| --- | --- |
| `AIN_HOME=<folder>` | Keeps settings and data under that folder instead of the system's |
| `AIN_ISLAND_TOP=<px>` | Puts the island that much lower on the screen |
| `AIN_TRY_COMMAND=<id>` | Runs a shortcut command (e.g. `clipboard.history`) two seconds after start |
| `AIN_TRY_SETTINGS=<place>` | Opens the settings window at a place (e.g. `notifications`, `widgets:clock`) two seconds after start |
| `AIN_TRY_NOTIFICATION=1` | Shows the sample notification of Settings → Notifications three seconds after start |
| `AIN_TRY_TAB=<id>` | Opens the island on a widget's tab (e.g. `clock`, or `more` for the More list) after start, and keeps it open whatever the pointer does |
| `AIN_TRY_FIXTURES=<list>` | Debug builds. Puts samples in the running app three seconds after start: `notes` (four notifications from three apps), `heard` (three lines of transcript), `wish-timer` (the Focus panel asks for a new countdown, as its ring does), `dnd` (checks that a focus keeps notifications quiet and lets them go, prints a line per check, exits 1 if one fails) |
| `AIN_TRY_SHOT=<file.png>` | Debug builds, Windows. Writes a picture of the overview five seconds after start (with `AIN_TRY_COMMAND=overview.show`), then exits. It is what the window paints: nothing of the screen under it |

The whole test strategy, and the systems CI tests on (Windows 11, Ubuntu, Fedora 43 and 44, all x64), is in
[docs/testing.md](docs/testing.md).

How the code is organized, and how to add a feature: [docs/architecture.md](docs/architecture.md).
Every built-in URL and folder can be overridden by an `AIN_*` environment variable: [docs/configuration.md](docs/configuration.md).

## Project layout

| Path | Content |
| --- | --- |
| `crates/ain-core/` | What AiN does without a window: each feature with one backend per OS (`windows.rs`, `linux.rs`), settings, secrets, AI providers, screen captures, updates |
| `crates/ain/` | The app: the island and its window on each platform, the widgets, the Settings window, the tray icon and global shortcuts; packaging metadata in its `Cargo.toml` |
| `vendor/sherpa-onnx/` | sherpa-onnx's prebuilt static libraries, as published upstream, with their `SHA256SUMS` |
| `npm/` | The npm packages (`@satcomx00/ain` and one per platform), built from a release's binaries: [docs/npm.md](docs/npm.md) |
| `vmtest/` | The app on real Fedora desktops, in Proxmox VMs (see its README) |
| `scripts/` | Helpers: the commit-msg hook's linter, fetching sherpa-onnx's Windows archive, building the PersonaPlex wheel |
| `package.json` (`ain-tools`) | Repository tooling only: commitlint and the VM test runner |
| `cliff.toml` | [git-cliff](https://git-cliff.org) changelog configuration |
| `.github/workflows/` | CI and release pipelines |

## Contributing

Commits follow [Conventional Commits](https://www.conventionalcommits.org) (`feat:`, `fix:`, `perf:`, `refactor:`, `docs:`, `ci:`, `build:`, `chore:`…).
They are linted in CI, and for pull requests the title is linted too, since it becomes the squash-merge commit message.

### Git hooks

[prek](https://prek.j178.dev) (0.5.5 or later) runs the same checks locally. Install it
(`uv tool install prek`, `mise use prek` or `cargo binstall prek`), then once per clone, from the repository root:

```sh
prek install --prepare-hooks
bun install        # commitlint, for the commit-msg hook
```

Hooks only run where the change is, and keep the slow ones for `git push`:

| | Every commit (staged files) | Every push (files in the pushed commits) |
| --- | --- | --- |
| Anywhere | whitespace, line endings, large files, merge markers, private keys, secrets (gitleaks), spelling (typos) | |
| `crates` | `cargo fmt` (fixes) | `cargo clippy`, `cargo test` |
| `vmtest` | `tsc` | |
| `.github/workflows` | actionlint, zizmor | |
| Commit message | commitlint | |

`prek run --all-files` runs the commit hooks on everything, `--hook-stage pre-push` the push ones.
To skip one hook once: `PREK_SKIP=cargo-test git push`. Configuration: [`prek.toml`](prek.toml) and the
`prek.toml` files of the two projects; spelling exceptions go in [`_typos.toml`](_typos.toml).

## CI and releases

Every push to `main` and every pull request runs:

- commit message linting (commitlint) and the repository's hooks (prek)
- `rustfmt`, then `clippy -D warnings` and `cargo test` with coverage on Linux and Windows (x64)
- the tests again on Fedora 43 and 44, in containers, against their own libraries; the `.rpm` built, installed with
  `dnf` and the installed app launched there
- the packaged app installed and launched on Windows (NSIS installer), and an AppImage built, uploaded as a workflow
  artifact and launched on a virtual display: each must start, show its window and keep running
  (`.github/scripts/launch-check*`)
- the npm packages built from stand-in binaries, installed from their tarballs and run
- the checker of the update manifest, against signed fixtures

The whole strategy is in [docs/testing.md](docs/testing.md).

Releases are continuous: every green CI run on `main` (a merged pull request, a push) can cut one. Pull requests
never release: only CI runs of pushes to this repository's `main` are considered.

1. git-cliff reads the Conventional Commits since the last tag. Only `feat`, `fix`, `perf` and breaking changes
   (`feat!:`, `BREAKING CHANGE:`) release; `docs`, `ci`, `chore`, `refactor`, `test`… wait for the next one.
2. It derives the bump (pre-1.0: a feature or a breaking change bumps the minor, anything else the patch), updates
   the workspace version in `Cargo.toml`, `Cargo.lock` and `CHANGELOG.md`, commits `chore(release): vX.Y.Z` and pushes
   the tag.
3. The app is built and packaged for Windows and Linux (x64) with `cargo packager` (plus an `.rpm`), each installer
   signed for the updater.
4. The release is published with the changelog section as its notes and its update manifest (`latest.json`, see
   [docs/updates.md](docs/updates.md)); then, when npm publishing is on, the npm packages ([docs/npm.md](docs/npm.md)).

Commits merged while CI runs are released together, by the run of the newest one. To release anyway, or to pick
the bump (`major` for 1.0.0), use **Actions → Release → Run workflow** on `main`: CI then runs first, as a gate.

If a build fails, the release stays a draft: fix the cause and re-run the failed jobs.

## License

[MIT](LICENSE) © 2026 Satcom
