# Verification notes: proving a change works, on two monitors

Working notes of the session that built the multi-monitor check. The how-to is in
[verifying-changes.md](verifying-changes.md) and `vmtest/README.md` ("Several monitors"); this file
keeps the reasoning and every attempt.

## Assumptions (made without asking)

1. "Can an agent verify its own change?" is about this repo's real surfaces: the GPUI app on Windows
   (the author's machine) and on the Fedora 44 dev VM (Proxmox 207, `192.168.1.181`). AiN has no
   login and no remote data: the "seed" is an isolated `AIN_HOME` plus a `settings.json`.
2. Nothing is pushed to `main`, no PR is opened, nothing is deployed. The branch stays local.
3. The dev VM is shared with the user: the harness may start throw-away processes there, never
   touch `~/AiN` or `~/dev/ain-native`, and stops what it starts.
4. A package installed on the VM for the harness (`dbus-daemon`) is acceptable when listed in the
   setup section of the vmtest README.
5. GNOME on Wayland runs AiN through XWayland (`island::native::windowing`), so the X11 backend is
   what real Fedora users hit; the harness reproduces exactly that environment.

## Goal and how it is measured

Goal: any agent can prove, with one command and a PASS/FAIL, how the overview (and the island)
behave with N monitors on Fedora, and the check must FAIL on the code that had the bug.

Measure: (a) steps and prior knowledge needed before the harness vs after, (b) the check's verdict
on the pre-fix binary (must be FAIL) and on the fixed one (must be PASS).

## Baseline (before building anything)

What a fresh agent had for the task "does the overview behave with two monitors on Fedora?":

- `bun run vmtest`: drives a real GNOME session, **one screen only**. No multi-monitor test.
- `make try` / `AIN_TRY_*`: Windows-first, one screen; `AIN_TRY_SHOT` is Windows-only.
- The VM has one virtual display (Proxmox `vga: virtio`: no second head without SPICE).
- The Proxmox MCP's `execute_vm_command` is blocked by policy; SSH works.
- My own session needed ~25 manual commands, 3 dead ends (see the log below) and tribal knowledge
  (the shim ignoring `rust-toolchain.toml`, XWayland's auth file, `dbus-run-session` missing).

Verdict of the existing suite on the reported bug: it cannot see it (green on a build that opens a
2880x900 overview over two monitors).

## Attempt log

1. **Proxmox MCP `execute_vm_command`**: blocked (`CMD_POLICY_NOT_ALLOWLISTED`, even `uname -a`).
   Dropped; SSH with the user's key works and is what vmtest uses.
2. **Second display through Proxmox** (`vga: qxl2`/SPICE): not tried. Changes the VM's hardware,
   needs a console client, and the desktop is the user's. Kept as a fallback.
3. **Headless GNOME Shell with virtual monitors** (`gnome-shell --headless --wayland
   --virtual-monitor WxH`, own D-Bus, own Wayland socket, `--unsafe-mode` for `Shell.Eval` and
   `Shell.Screenshot`): works, reproduces the bug. Needed `dbus-daemon` for `dbus-run-session`.
4. **First build failed**: the mise `cargo` shim ignores `rust-toolchain.toml` (1.99.1 instead of
   1.100.1) and `RUSTUP_TOOLCHAIN` did not help; `rustup run 1.100.1 cargo` did.
5. **First "Wayland" probe was not the user's case**: `windowing()` only goes through XWayland on
   GNOME (`XDG_CURRENT_DESKTOP`); without it AiN was a native Wayland client and the window was
   fine. A "gnome" mode that sets the user's environment is now the default of the harness.
6. **XWayland needs its auth file**: `XAUTHORITY` is `/run/user/UID/.mutter-Xwaylandauth.*` of the
   *headless* shell's own Xwayland (child of that gnome-shell), not the real session's.
7. **Fix** (`screens::area`): see PR #98.
8. **Where to put it**: not a new ad-hoc script folder: `vmtest/` already drives real GNOME
   sessions on these VMs (and has `shot`, `check`, `OFFLINE_ENV`). Added `guest/monitors.sh` (stand
   alone, reusable) and `guest/tests/99-monitors.sh` (the assertions), run by the existing runner.
9. **No XWayland process to find**: mutter starts XWayland on the first X11 client, so
   `pgrep -P <shell> Xwayland` found nothing in a systemd unit (it had in my manual run, where
   other clients had connected). Fixed: the display's name comes from the shell's journal ("Using
   public X11 display :N"), the authority file is the newest `.mutter-Xwaylandauth.*` made since a
   marker file created before the shell started.
10. **First marker was the temp dir itself**: `find -newer "$home"` failed because the shell creates
    `$home/xdg` and bumps the folder's mtime. A dedicated marker file fixed it.
11. **The portal's "Add Keyboard Shortcuts" dialog** took the focus and closed the overview (the
    test shell has a working GlobalShortcuts portal). The shell gets its own `XDG_CONFIG_HOME`
    and the build's grants (`shortcuts.dconf`) are loaded into it before AiN starts, as vmtest does on
    the real session. The dialog's window is still listed, but the overview survives it.
12. **The harness broke the existing suite** (found by an `Invalid MIT-MAGIC-COOKIE-1` line in its
    output): killed test shells leave `.mutter-Xwaylandauth.*` files behind and `lib.sh` took
    "the first one found", 11 stale ones deep. Removed the stale files and the orphan `Xwayland :2`
    (both mine), made `monitors.sh` delete what it created, and made `lib.sh` take the file of
    the Xwayland that serves `:0`.
13. **Mutation check** (the independent check of the check): the three files of `main` put back,
    rebuilt, test rerun: M01, M02, M04 FAIL with `2880x900 at 0,0` (the reported bug); M00, M03, M05
    (island) and M06 (one monitor) PASS, as they should: they don't depend on the bug. Fix restored:
    7/7 PASS, three runs in a row, no process or file left behind.

14. **Full pipeline on the dev VM** (`bun run vmtest --targets f44dev`, 34 min, 202 checks):
    163 PASS, 14 FAIL, 25 LOOK. Nine failures (every popup shortcut) came from one cause, found on
    the run's own screenshot: three stacked "Add Keyboard Shortcuts" dialogs listing "Overview",
    the command added without its entry in `shortcuts.dconf`. With the entry the nine pass.
15. **Guard**: a unit test compares the fixture with the commands the app binds; it fails on the
    old fixture and passes on the new one (so the next omission stops at `cargo test`).
16. **Zones checks on a direct VM** (5 failures): by design, not a regression: the runner never
    installs the extension there. Added a `SKIP` status (`skip ID WHAT WHY`, ⏭️, a "Skipped"
    section, JUnit `<skipped>`), `VMTEST_DIRECT=1` exported by the runner, and `zones_skipped`.
17. **Hypothesis refuted**: "the toasts' corner is computed on the whole X screen". Measured: the
    toast is 324 wide, 12 px from the right edge of the chosen monitor, on that monitor (both
    cases). Code unchanged; M07/M08 now guard it. The first M07 run failed once (the reading
    came before the toast); a longer toast (15 s) and a later reading fixed the timing, 3 runs green.
18. **"Panel cut at the bottom on a 720-pixel monitor"** is the column scrolling
    (`max_h(column_height)` + `overflow_y_scroll`), by design. Not changed.
19. **Pointer-following on X11** is unavailable where AiN runs on GNOME: under XWayland no client
    sees the pointer outside its own windows. Only a pure X11 session could, and no test target is one.

## Result

| | before | after |
|---|---|---|
| Steps for "overview on two monitors?" | ~25 commands and 3 dead ends | `guest/monitors.sh` (one command) or `guest/run.sh tests/99-monitors.sh` |
| Prior knowledge needed | the shim, XWayland auth, `dbus-run-session`, `windowing()` | in the README ("Several monitors") |
| Verdict on the buggy build | green suite (blind to it) | FAIL, with `2880x900 at 0,0` |
| Verdict on the fixed build | n/a | 7/7 PASS, 3 runs, ~40 s each |
| Side effects on the dev VM | — | none left (checked: processes, auth files, /tmp) |

## Not done, and why

- The full `bun run vmtest` was not run: it rebuilds a release binary on the VMs (long) and backs up
  and restores the dev desktop's state; the new test was run through the same guest runner
  (`run.sh`) on the dev desktop instead, with `VMTEST_NO_POINTER=1`. The Proxmox API token path
  (`PVE_TOKEN`) was not exercised.
- The templates (Silverblue 412/413) were not checked for `dbus-daemon`: the test then fails
  with "dbus-run-session is missing: dnf install dbus-daemon" at M00 rather than skipping.
- Pointer-following on X11, the toasts' corner and a 720-pixel-high monitor's clipped panel are
  separate findings (see PR #98), with no test yet: the harness can now show them.
- Windows has no equivalent harness for several monitors (a virtual display driver is needed).
