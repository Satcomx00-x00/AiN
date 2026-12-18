# Testing

How AiN is tested, what each layer proves, and on which systems. Everything here but the VM
tests runs in CI (`.github/workflows/ci.yml`) on every pull request and every push to `main`.

## The layers

| Layer | Tool | Where | What it proves |
| --- | --- | --- | --- |
| Unit, core | `cargo test` | `#[cfg(test)]` in `crates/ain-core/src/**` | Each feature's logic, its OS backend on the OS that has it, the settings file, secrets, AI providers, the updater's states |
| Unit, app | `cargo test` | `#[cfg(test)]` in `crates/ain/src/**` | What the views are drawn from: the settings as parsed, geometry, colors, each widget's state and wording, startup animations frame by frame, shortcuts, the screenshot editor's strokes and their compositing |
| Install & launch | shell, PowerShell | `.github/scripts/launch-check*` | The packaged app installs, starts, shows its window and keeps running without a crash |
| Real desktops | the VM runner | `vmtest/` | The app in GNOME (Wayland) sessions on Fedora VMs, with a real pointer and keyboard (see [below](#on-a-real-desktop-vm-tests)); run by hand |
| Release checks | Python | `.github/scripts/test-check-update-manifest.sh` | The update manifest a release publishes |
| npm packages | bun, npm | the `npm` job of `ci.yml` | The packages a release publishes (`npm/`), built from stand-in binaries, installed from their tarballs, started and uninstalled |

The views themselves (what GPUI draws for a given state) have no automated tests yet: they are
checked by eye, and through the launch checks. Logic is kept out of them, in plain functions that
are tested, so that a view is little more than layout.

## Systems

All x64 (64-bit).

| System | Runner | Unit | Install & launch |
| --- | --- | --- | --- |
| **Windows 11** | `windows-2025` | Rust (MSVC), with coverage | NSIS installer, silent, per user; the installed `AiN.exe` launched, its window found; uninstalled |
| **Linux (Ubuntu 24.04)** | `ubuntu-24.04` | Rust, with coverage | AppImage on Xvfb: the island's window must be on screen |
| **Fedora 43, 44, 45** | `fedora:43`, `fedora:44`, `fedora:45` containers | Rust, against Fedora's own PipeWire, Wayland and Vulkan | `.rpm` built (`cargo generate-rpm`), installed with `dnf`, the installed binary launched on Xvfb |

GitHub offers no hosted Windows 11 x64 runner. Windows Server 2025 is built from the same release
as Windows 11 24H2 (build 26100): the same kernel, Win32, WinRT media controls, Core Audio and
Capability Access Manager the backends use. To run on a real Windows 11 machine as well, register
it as a self-hosted runner and add it to the matrices.

## Coverage

`cargo llvm-cov` measures each OS's run; the summary is on the job's page and `lcov.info` is an
artifact. There is no single figure to hold the code to: each OS compiles only its own backends
(`windows.rs`, `linux.rs`), so every line is covered on the OS it runs on, and the two
reports together cover the code. What a CI machine can't do is tested by hand: the hardware smoke
tests, marked `#[ignore]`, list this machine's microphones and download the voice archives:

```sh
cargo test --workspace -- --ignored --nocapture
```

## Running the tests

```sh
cargo test --workspace     # everything, with this OS's backends
cargo llvm-cov --open      # coverage, in the browser (needs cargo-llvm-cov)
bun run vmtest             # the app on the Fedora VMs (needs the Proxmox host: see vmtest/README.md)
```

To look at the app without touching an installed one, see the `AIN_HOME`, `AIN_ISLAND_TOP` and
`AIN_TRY_COMMAND` variables in the README.

A debug build can also check itself, with its real services and no one at the keyboard
(`crates/ain/src/try_it.rs`):

```sh
AIN_HOME=target/try AIN_TRY_FIXTURES=dnd cargo run -p ain        # PASS/FAIL per check, exit code 1 on a failure
AIN_HOME=target/try AIN_TRY_COMMAND=overview.show AIN_TRY_FIXTURES=notes,heard AIN_TRY_SHOT=overview.png cargo run -p ain
```

`dnd` is the focus session's do not disturb, end to end: a focus turns quiet on, a notification
during it is kept but not shown, an urgent one still shows, and the focus ending turns quiet off.
The second line writes a picture of the overview with notifications and transcript in it.

## On a real desktop (VM tests)

`vmtest/` is the layer CI cannot run: the built app on real GNOME Wayland desktops in Proxmox,
driven with the kernel's input devices (uinput) and read through XWayland. It covers what an
Xvfb launch check cannot: hover and fold, tabs, click-through, text and pictures copied between
Wayland and X11, typing into a native Wayland app, the popups taking the keyboard, notifications
in the pill, as bubbles and as toasts, zones moving a window through AiN's GNOME Shell extension,
how the windows stand with GNOME, several monitors (a throw-away GNOME Shell with virtual
monitors, `vmtest/guest/monitors.sh`), and the desktop's global-shortcut portal. Its
stability files soak the island and measure memory, file descriptors and threads over time; its
shortcut file presses the real default shortcuts and checks the window or action each opens. See
[vmtest/README.md](../vmtest/README.md) for the targets (Fedora 43/44 clones, and the
Fedora 44 dev desktop tested in place), setup and the report's Metrics table.

```sh
bun install          # once, at the repository root
bun run vmtest --targets f44dev --tests stability,rapid,restart,shortcuts
```

These need the Proxmox host and its VMs, so they run on demand, not in CI.

The workflow for proving a change (reproduce, fix, add the check, mutation check, clean up), the
dev VM's commands and the several-monitors technique are in
[verifying-changes.md](verifying-changes.md).

## Writing tests

- Name tests after behavior: "reads the last text again, or stops a reading".
- Keep what a view shows in a plain function (`glance_of`, `describe`, `mark_of`…) and test that;
  the view only lays it out.
- Keep OS code thin and behind a small function or trait, and test the logic around it on every
  OS (see `common/models.rs`, `common/selection.rs`).
- A test may `unwrap`; code may not (`clippy.toml`).
