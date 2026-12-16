# VM tests

The app on real Linux desktops: each revision built on Fedora test VMs in Proxmox, then driven
in their GNOME (Wayland) session with a real pointer and keyboard. CI's launch check runs on a
virtual X display; this covers what only a desktop shows: XWayland, GNOME's window rules, the
clipboard between Wayland and X11 apps, typing through `ydotool`.

```sh
bun run vmtest                       # the working tree, on every target, every test
bun run vmtest --targets f44 --tests hover,tabs
bun run vmtest --targets f44dev --tests shortcuts
bun run vmtest --ref v0.11.0         # a commit, tag or branch
bun run vmtest --no-build            # again, on the build already on the VMs
bun run vmtest --list
```

All targets run at once. Each run writes `vmtest/results/<time>/`:

| | |
|---|---|
| `summary.md` | the matrix of checks × targets, failures, and what to check on screenshots |
| `junit.xml`, `results.json` | the same, for tools |
| `<target>/run.log` | everything: delivery, the build's output, each test's output |
| `<target>/shots/*.png` | the VM's screen when a test asked for it |

The exit code is 1 if a check failed or a target couldn't run.

## Targets

| target | template | test VM |
|---|---|---|
| `f43` | 9002 `TPL-FEDORA-43-SILVERBLUE` (GNOME 49) | 412 |
| `f44` | 9003 `TPL-FEDORA-44-SILVERBLUE` (GNOME 50) | 413 |
| `f44dev` | — (an existing dev desktop) | 207, `192.168.1.181` |

Set in [targets.ts](targets.ts). A test VM is a linked clone of its template, made on first use and
then kept, running, between runs (it's quicker, and the build is incremental). It is tagged
`vmtest`; the runner won't touch a VM without that tag. `--fresh` deletes and reclones it, `--stop`
shuts it down at the end.

`f44dev` is a **direct** target: the Fedora 44 Workstation dev desktop (VM 207) is tested in place,
as a real long-lived machine. The runner never clones, recreates or shuts it down (`--fresh` is
refused, `--stop` skips it), keeps its SSH host key between runs, and backs up the app's folders
and the desktop's portal permissions before the first test, restoring them after the last — every
test starts the app from its default settings, so the dev desktop's own state would otherwise be
lost. Each run writes its own timestamped backup (`~/vmtest/state-<time>`), and the five most recent
are kept: a run killed before it restores, or two runs that overlap, can't overwrite the backup that
holds the desktop's real state. Models are never copied (they are gigabytes) or removed. A direct
target needs a desktop user reachable over SSH (here `satcom`), a GNOME Wayland session on seat0,
and `ydotool`'s daemon with its socket in that user's runtime folder; see
[A direct VM](#a-direct-vm).

The zones checks (`Z*`, `X12*`) need AiN's GNOME Shell extension, which the runner never installs on a
direct VM: they are **skipped** there (⏭️), and run on the cloned targets (`--targets f44`).

The templates are Silverblue desktops prepared for AiN: auto-login, no lock screen, a compiler and
the libraries' headers, `ydotool` usable by the user. Their Proxmox notes say how. What a template
lacks for the revision under test, the runner brings (see [Offline guests](#offline-guests)): the
templates need not be remade when the toolchain moves.

A clone has the template's 2 cores and 4 GB. The first build of the native app (GPUI, llama.cpp,
thin LTO) takes over an hour on that and swaps; give the test VM more for it in Proxmox (8 cores
and 8 GB build it in 12 minutes), which the runner leaves as it finds. The template's own Tauri
build (`~/dev/AiN/ain/src-tauri/target`, 4 GB) can go when the clone's 30 GB disk runs short.

## A direct VM

A direct target is a desktop that already exists, so its preparation is not in the templates. The
dev desktop is set up once, as root:

```sh
# The tools the tests drive the desktop with, and the build's system libraries (those of
# .github/scripts/fedora-deps.sh).
dnf install -y ydotool xdotool python3-gobject pulseaudio-utils dbus-daemon gcc gcc-c++ cmake \
  pkgconf-pkg-config clang clang-devel file patchelf openssl-devel alsa-lib-devel dbus-devel \
  pipewire-devel wayland-devel mesa-libgbm-devel mesa-libEGL-devel libxcb-devel libXrandr-devel \
  libX11-devel libX11-xcb libxkbcommon-devel libxkbcommon-x11-devel fontconfig-devel \
  freetype-devel vulkan-loader-devel mesa-vulkan-drivers

# A GNOME session on seat0 without a greeter in the way.
cat >/etc/gdm/custom.conf <<'EOF'
[daemon]
AutomaticLoginEnable=True
AutomaticLogin=satcom
EOF

# ydotool's daemon must own its socket in the desktop user's runtime folder: Fedora's own unit
# leaves it root-only under /tmp, where the client does not look.
cat >/etc/systemd/system/ydotoold-ain.service <<'EOF'
[Unit]
Description=ydotool daemon for AiN VM tests
After=systemd-user-sessions.service
[Service]
ExecStart=/usr/bin/ydotoold --socket-path=/run/user/1000/.ydotool_socket --socket-own=1000:1000
Restart=always
RestartSec=2
[Install]
WantedBy=multi-user.target
EOF
systemctl daemon-reload && systemctl enable --now ydotoold-ain.service
```

Keep the test desktop unlocked and awake: an idle GNOME locks or blanks after a few minutes, and
the pointer and keys would then go to the lock screen. The runner enforces this on every target
(`quietDesktop`), but a direct VM should have it in its own session too. The runner restarts the
session when a setting changes (or a lock is up), so the test user needs passwordless sudo, as on
the templates:

```sh
# as root
echo 'satcom ALL=(ALL) NOPASSWD: ALL' >/etc/sudoers.d/90-ain-vmtest
chmod 0440 /etc/sudoers.d/90-ain-vmtest

# as the desktop user (satcom)
gsettings set org.gnome.desktop.session idle-delay 0
gsettings set org.gnome.desktop.screensaver lock-enabled false
gsettings set org.gnome.desktop.screensaver idle-activation-enabled false
gsettings set org.gnome.settings-daemon.plugins.power idle-dim false
gsettings set org.gnome.settings-daemon.plugins.power sleep-inactive-ac-type nothing
```

The guest scripts choose a Python with PyGObject for the Gtk clipboard helpers (a mise-installed
Python usually has none), use the distribution's `gnome-text-editor` when the Text Editor flatpak
is not installed, and export `YDOTOOL_SOCKET` so the client talks to the daemon above.

The pointer is an **absolute uinput device**, built from `guest/ain-pointer.c` on the guest (needs
`cc`) and started as a transient root service with a FIFO in the desktop user's runtime folder.
A synthetic *relative* mouse goes through the desktop's pointer acceleration; on the dev VM a long
move is scaled ~2x, so the pointer misses the pill. Absolute events are not accelerated, and the
helper moves to an exact screen pixel. When it can't be built or started (no sudo, no compiler),
the scripts fall back to ydotool's relative moves.

## The settings the tests drive

Before each target, the runner writes `guest/settings.test.json` (`TEST_SETTINGS` in
[lib/deliver.ts](lib/deliver.ts)): `general.greeting` set to `"none"`, the default glance spots,
the tab order in `TABS` (media, clock, timer, volume, clipboard, stats, privacy, dictation,
tts, persona, then four more behind the More tab), and every widget named in `seen` (a widget a
settings file doesn't know is placed where the default layout has it, whatever the tabs say); the
app fills in its defaults for the rest. `start_app` writes it after wiping the app's folders, so
every test drives the same layout; a test that needs another setting merges it over these
(`SETTINGS_EXTRA='{"notifications":{"format":"toast"}}'`), and one that needs a development hook
of the README names it in `APP_ENV` (`APP_ENV=(AIN_TRY_TAB=clock)`). The startup animation is
off so the island is interactive from the first second; it has its own unit tests.

The **GlobalShortcuts grant** is seeded before each start from `guest/shortcuts.dconf`, the
defaults the build binds. The portal then binds them without showing its "Add Keyboard Shortcuts"
dialog — a Wayland window under the island, at the top of the screen, whose Add button's
mnemonic and position vary with gnome-control-center. When a command gets or loses a default
shortcut, the fixture no longer matches and the dialog shows at every start: answer it once on a
test VM (`reset_shortcut_grant`, start the app, click Add) and save
`dconf dump /org/gnome/settings-daemon/global-shortcuts/` as the new fixture.
A unit test (`shortcuts::tests::the_vm_tests_grant_every_shortcut_the_app_binds`) compares the fixture
with the commands the app binds, so a command added without its entry fails `cargo test` before it
fails nine checks here.
`answer_shortcuts_dialog` handles the dialog when nothing is stored at all (clicking the header's
Add, then the keyboard). The runner backs up and restores the desktop's own grant after the run.

## Stability and shortcuts

The suite is more than one check per feature; it also runs the app hard and measures what happens:

| File | What it proves |
|---|---|
| `15-locale` | dates and times in the session's locale; `AIN_TRY_TAB` opens a tab without the pointer |
| `40-click-through` | only the pill takes the pointer: clicks elsewhere in the island's window reach a window under it |
| `50-clipboard` | text and a picture copied by a Wayland app land in the history; its popup puts a clip back |
| `65-palette` | the command palette takes the keyboard, finds an app and starts it |
| `91-stability` | 20 hover/open/tab/fold cycles: still alive, centered, one window, bounded memory, file descriptors and threads |
| `92-rapid` | rapid open/fold at the island's edge and quick tab clicks: no crash, no stale window, no drift |
| `93-restart` | three stop/start cycles with settings kept: folded, centered, one process, Settings still opens |
| `94-shortcut-soak` | the clipboard shortcut fired ten times: popup each time, no leftover window, no leak |
| `95-shortcuts` | the real global shortcuts through GNOME's portal: popup commands, the zones picker moving a window (through AiN's GNOME Shell extension), capture, action commands, and the grant surviving a restart |
| `96-environment` | the desktop itself: GNOME on seat0, XWayland, ydotool, and the GlobalShortcuts / RemoteDesktop / Screenshot portals |
| `97-window-rules` | how the windows stand with GNOME: the island unmanaged (above, on every workspace, in no list) with shaped input; Settings an ordinary window, under the island |
| `98-notifications` | the sample notification in the pill, as a bubble and as a toast: shown, taking the pointer only where drawn, gone when its time is up |
| `99-monitors` | several monitors: the overview covers the one it belongs to (the primary, or the one picked in Settings), the island and a toast are on it, not stretched over all as GPUI's one X11 display would have it; on a throw-away desktop with virtual monitors (see [Several monitors](#several-monitors)) |

Numbers are reported with `metric ID NAME VALUE` and collected in the summary's **Metrics** table
(and in `results.json`), so a leak shows as a trend across runs even while the checks still pass.
The stability files ask for more time with `# timeout: 900` at the top of the file; the runner
reads that directive (300 s otherwise).

## Several monitors

The test desktops have one screen (Proxmox's `virtio` display has one head), and GNOME can't add a
monitor to a running session. [guest/monitors.sh](guest/monitors.sh) builds the second one: a
throw-away GNOME Shell (`gnome-shell --headless --virtual-monitor 1600x900 --virtual-monitor
1280x720`), on its own D-Bus session, Wayland socket, XWayland and dconf, apart from the user's
session; AiN runs in it as it runs on GNOME (through XWayland, the environment `windowing()`
asks for), and the shell says where each window went. `99-monitors` asserts on that; the script
also stands alone, to look at any change on N monitors:

```sh
# on the desktop VM, as its user (ssh satcom@192.168.1.181)
guest/monitors.sh --bin ~/vmtest/ain --monitors 1600x900,1280x720 --shot /tmp/two.png
#   MONITOR 0 0 0 1600 900
#   MONITOR 1 1600 0 1280 720
#   WINDOW dev.satcom.ain 98 32 1404 404 0      <- the island
#   WINDOW dev.satcom.ain 0 0 1600 900 0        <- the overview: x y width height monitor
guest/monitors.sh --settings '{"general":{"screen":"Meta-1"}}'   # the second monitor picked in Settings
guest/monitors.sh --command palette.open                       # any AIN_TRY_COMMAND, instead of the overview
BIN=~/ain/target/debug/ain VMTEST_NO_POINTER=1 guest/run.sh guest/tests/99-monitors.sh   # the test alone, on another build
```

`--shot` saves the test shell's own desktop (never the user's screen). It needs `dbus-run-session`
(`dnf install dbus-daemon`, in the setup above) and exits 2 with an `ERROR` line when it can't run.
It stops what it started and touches nothing else on the machine: its files are under `/tmp` (and
its XWayland's authority file, which it removes), its units are `vmtest-monitors-*`. The monitors are named `Meta-0`, `Meta-1`… (the id Settings saves).
The test fails on the build before the fix of the overview that covered both monitors
(2880×900 on 1600×900 + 1280×720) and passes after.

The workflow around it (reproduce, mutation check, cleanup) and the pitfalls are in
[docs/verifying-changes.md](../docs/verifying-changes.md).

## What this machine needs

- `git`, `bun`, `cargo`, `ssh` and `tar` on PATH.
- SSH as root to the Proxmox host (`ssh root@192.168.1.100` without a password): screenshots come
  from QEMU's monitor, and the host's CA (which the API's certificate is checked against) is read
  that way. `PVE_CA` can point at the CA's PEM instead.
- An API token: `PVE_TOKEN` (`user@realm!name=secret`), or the Proxmox MCP server's config
  (`~/.config/proxmox-mcp/config.json`, or `PVE_CONFIG`). `PVE_HOST` and `PVE_NODE` override the
  host and node.

## Offline guests

The VMs have no internet, so everything comes from this machine, cached in `vmtest/.cache`:

1. **The revision**: a detached worktree at the commit under test (by default `git stash create`'s
   snapshot of the working tree's tracked files: untracked files aren't tested, but for the guest
   scripts, which are sent from the working tree as they are). Guests build it with
   `cargo build --release -p ain`.
2. **Crates**: `cargo vendor` once per `Cargo.lock`; each guest is sent only the crates it lacks.
3. **Rust**: the toolchain `rust-toolchain.toml` pins, as the release's own installers (`rustc`,
   `cargo`, `rust-std`) from static.rust-lang.org, each checked against its SHA-256, installed
   for the desktop user in `~/.local/opt/rust-<version>`. The template's own Rust (whatever was
   stable when it was made) is left alone.
4. **Tools**: CMake (for libopus and llama.cpp) from Kitware, checked against its SHA-256.
   sherpa-onnx's libraries come with the source (`vendor/sherpa-onnx`): the build downloads nothing.
5. **Libraries without their development package**: the native app links `libxkbcommon-x11`,
   which the templates have (GNOME needs it) without the `-devel` package's `lib….so` name. The
   build gives the linker that name from a folder of its own (`~/vmtest/syslibs`, on
   `LIBRARY_PATH`). A library the template doesn't have at all still needs a new template
   (`.github/scripts/fedora-deps.sh` lists them).

The guest builds in its own target folder (`~/vmtest/target`), kept between runs.

After the build, the runner installs AiN's GNOME Shell extension for zones from the source under
test, as the Install button of Settings → Zones does, and restarts the session the first time
(GNOME loads extensions at login): on GNOME's Wayland, zones do nothing without it. Never on a
direct VM, whose extensions are its user's.

The test VMs' network may well reach the internet, whatever this section's title says. The tests
count on the app being offline all the same (an install that can't work must say why, and nothing
may download gigabytes): `launch_app` starts it with every address it or its tools would fetch
from set to a closed local port (`OFFLINE_ENV` in [guest/lib.sh](guest/lib.sh)).

## The desktop

Before the tests, the runner makes sure GNOME is in a state to be driven:

- **The session on screen**: after a reboot, the seat can show GDM's greeter while the auto-login
  session runs on unseen (its windows exist but aren't shown; input goes to the greeter). The
  runner switches the seat back to the session.
- **No banners**: notification banners appear at the top centre, over the island (GNOME 49's
  "Support GNOME" reminder blocked every hover). Banners and that reminder are turned off; the
  first time, the VM restarts so a banner already up goes away.
- **No overview**: GNOME opens its overview at login; `start_app` leaves it.

## Writing a test

A test is a bash file in [guest/tests](guest/tests), run in the desktop session in name order; it
prints its results, one line each. Helpers come from [guest/lib.sh](guest/lib.sh):

```bash
# Clicking the stats tab shows CPU and memory.
ensure_app                     # the app running (start_app: restart from the test settings)
tab stats                      # open the island and click a tab (names in TABS, or "more")
pill "$(island)"               # the pill's X Y WIDTH HEIGHT (the island's input, on screen)
check T20 "stays open" '[ "$HEIGHT" -gt 100 ]' "${WIDTH}x$HEIGHT"
shot stats                     # the VM's screen, saved as shots/stats.png
look T21 "CPU and RAM bars show" stats
fold_island
```

- `check ID WHAT CONDITION DETAIL`: PASS or FAIL; DETAIL says what was seen.
- `look ID WHAT SHOT`: a result only a screenshot shows; listed in the summary to check.
- `skip ID WHAT WHY`: a check that can't apply on this target: shown as ⏭️ and listed in the summary's
  "Skipped" section, neither a pass nor a failure. The runner exports `VMTEST_DIRECT=1` to the guest of a
  direct VM; `zones_skipped` (lib.sh) is true there when AiN's GNOME Shell extension isn't installed.
- `metric ID NAME VALUE`: a number for the summary's Metrics table.
- `wait_for SECONDS CONDITION` rather than `sleep`: GNOME and the app take their time,
  more on a busy host.
- The pointer: `reach X Y` onto the island, `glide_to`/`hover_click` within it, `point X Y`
  elsewhere, `click`; keys: `keys CODE...` (Linux key codes, the same whatever the keyboard
  layout), `chord KEYCODE MODIFIER...` for a global shortcut.
- The app: `start_app` (the test settings, plus `SETTINGS_EXTRA`, with `APP_ENV`), `restart_app`
  (settings kept), `stop_app`, `app_alive`, `app_log`, `resources PID` (RSS, file descriptors,
  threads), `cycle_tabs N`, `cycle_settings N`, `gear`.
- The app's windows have no titles but Settings': they are found by their X11 class and told
  apart by what they are. `island`, `settings_window`, `window_role WINDOW` (island, settings,
  popup, toasts, cover), `app_windows`, `window_count`, `snapshot_windows` then
  `wait_new_window` (sets `NEW_WINDOW`), `window_visible`, `wait_window_gone`, `unmanaged WINDOW`.
- Geometry: `wgeom WINDOW` (the window itself: `WX WY WW WH`), `geom WINDOW` (the part that takes
  the pointer: its input shape's bounds), `pill WINDOW` (the pill's own part of it),
  `shape_rects WINDOW` (every rectangle), `panel_origin`, `tab_point INDEX`, `gear_point`.
- Move as a hand does: XWayland sees the pointer only over X11 windows, so the island notices it
  leave only if it crosses its input's edge (`fold_island` glides out), and it opens on a hover
  that lasts, not on a jump across it.
- A click through a see-through window is proved by what is under it: `guest/target.py` opens an
  X11 window that logs the presses it gets (see `40-click-through`).
- Each file should stand alone (`ensure_app`, `open_island`/`fold_island`), so `--tests` can pick
  any; one that starts the app with `AIN_TRY_TAB` stops it at its end (that island never folds).
- A file that soaks starts with `# timeout: 900`: the runner allows that many seconds instead of 300.

The island's window is one fixed, see-through canvas (840 × 404, widened up to the screen's width
for the bubbles beside the pill); the pill and the open panel are drawn at its top centre, and
`guest/lib.sh` places the tabs and the gear from the panel's layout in
`crates/ain/src/island/mod.rs` (`PANEL_W`, `PAD`, `HEAD_H`, `TAB_SLOTS`…), at the Normal pill size
on an unscaled screen. The tabs (`TABS`, `TAB_SLOTS`) follow the test settings: update
them when the layout or the panel changes. The screenshots of `30-tabs` show what each click opened.
