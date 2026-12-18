# Verifying a change

How to prove that a change to AiN works in the real app, not only in unit tests: what each
surface gives you, the workflow to follow, and the technique for what has no screen to look at
(several monitors). The layers of automated tests are in [testing.md](testing.md); the VM runner
is in [vmtest/README.md](../vmtest/README.md); the attempts that led here are in
[verification-notes.md](verification-notes.md).

## What can be run and read

| To check | Run | Read |
|---|---|---|
| Logic | `cargo test --workspace` | the test output |
| The app, Windows | `make try` (isolated folder `target/try`), `AIN_TRY_COMMAND`, `AIN_TRY_TAB`, `AIN_TRY_FIXTURES`, `AIN_TRY_SHOT=<png>` | the picture of the overview (`AIN_TRY_SHOT` draws the window alone, never the desktop); stderr |
| The app, Fedora, one screen | `bun run vmtest --targets f44dev --tests <name>` | `vmtest/results/<time>/summary.md`, `run.log`, `shots/` |
| The app, several monitors | `vmtest/guest/monitors.sh` and `tests/99-monitors.sh` (below) | `MONITOR` / `WINDOW` lines, a picture of the test desktop |
| A feature's behaviour | the debug-only checks: `AIN_TRY_FIXTURES=dnd` prints `PASS`/`FAIL` and exits non-zero | stdout |

AiN has no login and no remote data. The "seed" is an isolated profile: `AIN_HOME=<folder>` keeps
settings and data under it, and a `config/settings.json` written there before the start sets what
the run needs (`{"general":{"screen":"Meta-1"}}`). Never run a check on the user's own profile.

## Workflow

1. **Reproduce first.** Get the reported problem to show in a measurement (a number, a rectangle, a
   `FAIL` line) before reading the code for the cause. A check that has never failed proves
   nothing.
2. **Find the cause in the source it runs on.** GPUI's backends are in `~/.cargo/registry/src/`
   (`gpui-pre-linux-*`, `gpui-pre-windows-*`): read how a display, a window or an event is made
   before assuming. (For several monitors: an X11 display is the whole X screen.)
3. **Fix, then add the check** to the layer that could see it. A bug a test layer could not see
   means a layer is missing: build it (this is how `99-monitors` came to be).
4. **Mutation check.** Put the old code back (`git show main:<file>`), rebuild, run the check: it
   must fail, with the message that names the bug. Then restore the fix: it must pass, three
   runs in a row (a flaky check is worse than none).
5. **Clean up what the check started** and verify it (processes, units, files under `/tmp` and
   `/run/user/<uid>`): the next run, and the user's session, must not feel it.
6. **Report what was not verified** as plainly as what was.

## Fedora: the dev VM

Proxmox 207, `VM-FEDORA-DEV`, `192.168.1.181`, user `satcom` (SSH key). It is the user's own
desktop: never touch `~/AiN` or `~/dev/ain-native`, work in a folder of your own.

```sh
# the tree under test, without git history, into a folder of its own
git archive HEAD | ssh satcom@192.168.1.181 'rm -rf ~/ain-check && mkdir ~/ain-check && tar -x -C ~/ain-check'
# build with the pinned toolchain: the mise `cargo` shim ignores rust-toolchain.toml
ssh satcom@192.168.1.181 'cd ~/ain-check && rustup run 1.100.1 cargo build -p ain'   # first build ~9 min, then ~30 s
# one test file, on that build, with the runner's helpers (no pointer service needed)
ssh satcom@192.168.1.181 'cd ~/ain-check/vmtest/guest && VMTEST_NO_POINTER=1 BIN=$HOME/ain-check/target/debug/ain ./run.sh tests/99-monitors.sh'
```

- The Proxmox MCP's `execute_vm_command` is blocked by a command policy (even `uname -a`): use
  SSH, as `vmtest` does.
- Changed files can be sent one by one with `scp` and rebuilt incrementally.
- The full `bun run vmtest` rebuilds a release binary, and on this VM backs up and restores the
  desktop's app state; use it for the broad run, `run.sh` for one file.

## Several monitors without a second display

The test VMs have one display head, and GNOME cannot add a monitor to a running session. The
technique is to give the app a desktop of its own: `vmtest/guest/monitors.sh` starts

```
dbus-run-session -- gnome-shell --headless --wayland --wayland-display=vmtest-monitors \
    --unsafe-mode --virtual-monitor 1600x900 --virtual-monitor 1280x720
```

as a user unit (`vmtest-monitors-shell`), with its own `XDG_CONFIG_HOME` (so nothing reaches the
user's dconf), then AiN as a second unit with the environment of a GNOME session:
`WAYLAND_DISPLAY` and `DISPLAY` (the shell's XWayland), `XDG_CURRENT_DESKTOP=GNOME`, a private
`AIN_HOME`, and `AIN_TRY_COMMAND=overview.show`. `windowing()` only goes through XWayland on
GNOME, so without `XDG_CURRENT_DESKTOP` the app would be a native Wayland client and miss the
bug. `--unsafe-mode` gives `org.gnome.Shell.Eval` (the windows' rectangles and the monitor each is
on) and `org.gnome.Shell.Screenshot` (a picture of the test desktop only).

```sh
guest/monitors.sh --monitors 1600x900,1280x720 --shot /tmp/two.png
#   MONITOR 1 1600 0 1280 720
#   WINDOW dev.satcom.ain 0 0 1600 900 0      <- x y width height monitor
guest/monitors.sh --settings '{"general":{"screen":"Meta-1"}}'
guest/monitors.sh --command palette.open
```

Needs `dbus-run-session` (`dnf install dbus-daemon`). Exits 2 with an `ERROR` line when it can't
run. Open the picture (`scp` it back) to judge a rendering; assert on the rectangles to guard a
behaviour, as `tests/99-monitors.sh` does.

### What it taught

- GPUI's X11 backend has **one display per X screen, and an X screen spans every monitor**; the
  Wayland backend lists outputs one by one. Code that sizes a window to `display.bounds()` is
  right on Windows and Wayland and wrong on X11, and GNOME runs AiN on X11 (XWayland). The chosen
  monitor's rectangle comes from RandR (`screens.rs`, `area`).
- Under XWayland no app can see the pointer outside its own windows: "the screen under the
  pointer" is unavailable there; the chosen screen is used.

## Pitfalls

- **XWayland starts on demand.** Mutter launches it when the first X11 client connects: there is
  no process to find before the app starts. Read the display's name in the shell's journal
  (`Using public X11 display :N`), and the authority file as the newest
  `/run/user/<uid>/.mutter-Xwaylandauth.*` made since a marker file created before the shell.
- **Authority files outlive a killed shell.** The guest helpers (`lib.sh`) used to take the first
  one found; stale ones made them fail with `Invalid MIT-MAGIC-COOKIE-1 key`. They now use the
  file of the Xwayland serving `:0`, and `monitors.sh` removes what it made (those files, and the
  shell's Wayland socket and lock). After any
  experiment: `pgrep -a Xwayland`, `ls -A /run/user/<uid> | grep Xwaylandauth`.
- **The shortcuts portal's dialog** ("Add Keyboard Shortcuts") takes the focus and closes the
  overview. Grant the build's shortcuts first (`vmtest/guest/shortcuts.dconf`, loaded into the
  test shell's own dconf). When a command gains or loses a default shortcut, regenerate the file.
- **The dconf fixture goes stale silently.** A command added without its entry in
  `vmtest/guest/shortcuts.dconf` makes the portal show its dialog at every start (nine checks fail:
  every popup shortcut). `cargo test` now catches it
  (`the_vm_tests_grant_every_shortcut_the_app_binds`); the fix is the entry, or a fresh
  `dconf dump /org/gnome/settings-daemon/global-shortcuts/`.
- **A direct VM can't run the zones checks**: the runner never installs AiN's GNOME Shell
  extension there. They report `SKIP`, not `FAIL`; run `--targets f44` for them.
- **`pgrep -f` matches the command that runs it**, and a wait loop built on it never ends. Use
  `pgrep -x`, or `systemctl --user is-active`.
- **A fresh shell greets with "Welcome to Fedora" and its tour**, over the app's windows in a
  picture. `monitors.sh` marks the tour as seen (`org.gnome.shell welcome-dialog-last-shown-version`
  in the test shell's dconf, written before anything else).
- **A settings page can be shot the same way**: `--command "" --env AIN_TRY_SETTINGS=widgets:clock
  --shot page.png`. Options of a widget go under `options` in `--settings`
  (`{"options":{"overview":{"hidden":["today"]}}}`); a key at the top level is silently ignored.
- **GNOME Shell opens on its Activities view**, over every window: `Main.overview.hide()` before
  listing windows or taking a picture.
- **Only stop what you started.** Name units (`vmtest-monitors-*`), keep temp files under `/tmp`
  with a recognisable prefix, and never `pkill` a pattern that could match the user's session.

## Adding a check

A guest test is a bash file in `vmtest/guest/tests/`, run in name order by `vmtest/guest/run.sh`
(see "Writing a test" in the vmtest README). For a new multi-monitor behaviour, call
`monitors.sh` with the monitors and settings it needs and assert on `MONITOR` / `WINDOW` lines;
give each `check` a detail that says what was seen (`2880x900 at 0,0, the monitor is 0 0 1600
900`), so a failure explains itself. Then do step 4 of the workflow.
