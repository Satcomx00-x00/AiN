/** Getting a guest from its template's state to the build under test, offline. */
import { writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import type { Guest } from "./guest.ts";
import type { Host, Stage, Vendor } from "./stage.ts";

/** Where everything lives on the guest. */
export const REMOTE = "~/vmtest";

const ENV = `
export PATH=$HOME/.local/bin:$HOME/.cargo/bin:$HOME/.local/share/mise/shims:$PATH
`;

/**
 * Waits for the auto-login GNOME session (the shell, its Wayland socket, XWayland's cookie), and
 * makes sure it's the one on screen: the seat can be on GDM's greeter instead (seen after a
 * reboot), where the session runs on unseen, and the pointer and keys go to the greeter.
 */
export async function waitDesktop(guest: Guest): Promise<void> {
  await guest.ok(
    `for i in $(seq 1 90); do
       pgrep -u "$(id -u)" -x gnome-shell >/dev/null && [ -S /run/user/$(id -u)/wayland-0 ] &&
         ls /run/user/$(id -u)/.mutter-Xwaylandauth.* >/dev/null 2>&1 && break
       sleep 2
     done
     mine=$(loginctl list-sessions --no-legend | awk -v u="$(id -u)" '$2 == u && $4 == "seat0" { print $1; exit }')
     [ -n "$mine" ] || { echo "no GNOME session on seat0 after 180s"; exit 1; }
     for i in $(seq 1 10); do
       [ "$(loginctl show-seat seat0 -p ActiveSession --value)" = "$mine" ] && exit 0
       sudo loginctl activate "$mine"
       sleep 2
     done
     echo "seat0 shows session $(loginctl show-seat seat0 -p ActiveSession --value), not ours ($mine)"; exit 1`,
    "waiting for the desktop",
  );
}

/**
 * Keeps GNOME's own pop-ups off the screen, and the session awake and unlocked: a notification
 * banner sits at the top centre, over the island, and an idle desktop locks or blanks after a few
 * minutes, sending the pointer and keys to the lock screen instead of the app. Returns true if a
 * setting changed: a banner already showing (or a lock already up) stays until the session restarts.
 */
export async function quietDesktop(guest: Guest): Promise<boolean> {
  const out = await guest.ok(
    `export XDG_RUNTIME_DIR=/run/user/$(id -u)
     set_off() {
       gsettings writable "$1" "$2" >/dev/null 2>&1 || return 0
       [ "$(gsettings get "$1" "$2")" = false ] && return 0
       gsettings set "$1" "$2" false && echo changed
     }
     # set VALUE: writes it when the schema has it, and says when the value really changed.
     set() {
       local before after
       before=$(gsettings get "$1" "$2" 2>/dev/null) || return 0
       gsettings set "$1" "$2" "$3" 2>/dev/null || return 0
       after=$(gsettings get "$1" "$2" 2>/dev/null)
       [ "$before" = "$after" ] || echo changed
     }
     set_off org.gnome.desktop.notifications show-banners
     set_off org.gnome.settings-daemon.plugins.housekeeping donation-reminder-enabled
     set_off org.gnome.desktop.screensaver lock-enabled
     set_off org.gnome.desktop.screensaver idle-activation-enabled
     set_off org.gnome.settings-daemon.plugins.power idle-dim
     set org.gnome.desktop.session idle-delay 0
     set org.gnome.settings-daemon.plugins.power sleep-inactive-ac-type "'nothing'"`,
    "turning GNOME's notifications and screen lock off",
  );
  return out.includes("changed");
}

/**
 * Whether GNOME's helper that draws X11 windows' title bars (mutter-x11-frames) quit in this
 * session: it does on an X error (a window destroyed under it), isn't started again, and GNOME then
 * keeps every decorated X11 window hidden ("Iconic"). Only a new session brings it back.
 */
export async function framesHelperDied(guest: Guest): Promise<boolean> {
  const r = await guest.sh(`journalctl --user -b --no-pager -o cat SYSLOG_IDENTIFIER=mutter-x11-frames 2>/dev/null | grep -q "X Window System error"`);
  return r.code === 0;
}

/**
 * Whether the session is locked or showing the screensaver: the app's windows exist, but the
 * pointer and keys would go to the lock screen. A reboot with lock-enabled off comes back unlocked.
 */
export async function screenLocked(guest: Guest): Promise<boolean> {
  const r = await guest.sh(
    `export XDG_RUNTIME_DIR=/run/user/$(id -u)
     gdbus call --session --dest org.gnome.ScreenSaver --object-path /org/gnome/ScreenSaver \
       --method org.gnome.ScreenSaver.GetActive 2>/dev/null | grep -q true`,
  );
  return r.code === 0;
}

/** Restarts the guest and waits for its desktop again. */
export async function reboot(guest: Guest): Promise<void> {
  await guest.exec("sudo systemctl reboot");
  await new Promise((r) => setTimeout(r, 15_000));
  await guest.waitSsh();
  await waitDesktop(guest);
}

/** The state a direct VM's tests would overwrite: the app's folders and the desktop's permissions. */
const STATE_DIRS = [
  ".config/dev.satcom.ain",
  ".cache/dev.satcom.ain",
  ".local/share/dev.satcom.ain",
  ".local/share/flatpak/db",
  ".local/share/xdg-desktop-portal",
  ".config/xdg-desktop-portal",
];

/**
 * Saves a direct VM's app state before the tests wipe it (every test starts the app from its
 * default settings). Models are left where they are, too big to copy and never removed. Returns
 * the folder to pass to `restoreState`.
 */
export async function backupState(guest: Guest): Promise<string> {
  // One folder per run, never reused: a run that is killed before restoring (or two runs that
  // overlap) must not overwrite the backup that still holds the desktop's real state. The five
  // most recent are kept.
  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  const dir = `${REMOTE}/state-${stamp}`;
  await guest.ok(
    `export XDG_RUNTIME_DIR=/run/user/$(id -u) DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus
     mkdir -p ${dir}
     for d in ${STATE_DIRS.join(" ")}; do [ -e "$HOME/$d" ] && echo "$d"; done > ${dir}/dirs
     [ -s ${dir}/dirs ] && tar -C "$HOME" --warning=no-file-ignored --exclude='.local/share/dev.satcom.ain/models' -cf ${dir}/state.tar -T ${dir}/dirs || : > ${dir}/state.tar
     dconf dump /org/gnome/settings-daemon/global-shortcuts/ > ${dir}/shortcuts.dconf 2>/dev/null || : > ${dir}/shortcuts.dconf
     ls -1dt ${REMOTE}/state-* 2>/dev/null | tail -n +6 | xargs -r rm -rf`,
    "backing up the app state",
  );
  return dir;
}

/** Puts a direct VM back as it was: the app stopped, its folders and permissions restored. */
export async function restoreState(guest: Guest, dir: string): Promise<void> {
  await guest.ok(
    `export XDG_RUNTIME_DIR=/run/user/$(id -u) DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus
     systemctl --user stop vmtest-ain 2>/dev/null || true
     sudo -n systemctl stop vmtest-pointer 2>/dev/null || true
     sudo -n systemctl reset-failed vmtest-pointer 2>/dev/null || true
     rm -f /run/user/$(id -u)/ain-pointer.fifo 2>/dev/null || true
     # The models are gigabytes: they are kept where they are by a rename *within the same
     # filesystem* (a move to /tmp would copy them there and back), never copied.
     models=$HOME/vmtest/models-aside
     data=$HOME/.local/share/dev.satcom.ain
     if [ -d "$models" ]; then mkdir -p "$data" && mv "$models" "$data/models"; fi
     if [ -d "$data/models" ]; then mv "$data/models" "$models"; fi
     for d in $(cat ${dir}/dirs 2>/dev/null); do
       case "$d" in
         .local/share/dev.satcom.ain) find "$HOME/$d" -mindepth 1 -maxdepth 1 ! -name models -exec rm -rf {} + 2>/dev/null || true ;;
         *) rm -rf "$HOME/$d" ;;
       esac
     done
     if [ -s ${dir}/state.tar ]; then tar -C "$HOME" -xf ${dir}/state.tar; fi
     if [ -d "$models" ]; then mkdir -p "$data" && mv "$models" "$data/models"; fi
     dconf reset -f /org/gnome/settings-daemon/global-shortcuts/ 2>/dev/null || true
     if [ -s ${dir}/shortcuts.dconf ]; then dconf load /org/gnome/settings-daemon/global-shortcuts/ < ${dir}/shortcuts.dconf 2>/dev/null || true; fi`,
    "restoring the app state",
  );
}

/**
 * AiN's GNOME Shell extension for zones, as the Install button of Settings → Zones puts it in
 * place: the files of the source under test in the user's extensions folder, and the extension
 * turned on. GNOME on Wayland lets no app name the focused window or move another's, so zones
 * do nothing there without it. Returns true when it was installed or changed: GNOME Shell loads
 * extensions at login only, so the session must start again.
 */
export async function ensureZonesHelper(guest: Guest): Promise<boolean> {
  const out = await guest.ok(
    `export XDG_RUNTIME_DIR=/run/user/$(id -u) DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus
     src=${REMOTE}/src/crates/ain-core/src/features/zones/gnome
     [ -f $src/extension.js ] || exit 0
     uuid=$(sed -n 's/.*"uuid": *"\\([^"]*\\)".*/\\1/p' $src/metadata.json)
     [ -n "$uuid" ] || exit 0
     to=$HOME/.local/share/gnome-shell/extensions/$uuid
     if ! cmp -s $src/extension.js "$to/extension.js" || ! cmp -s $src/metadata.json "$to/metadata.json"; then
       mkdir -p "$to" && cp $src/extension.js $src/metadata.json "$to/" && echo changed
     fi
     enabled=$(gsettings get org.gnome.shell enabled-extensions)
     case "$enabled" in
       *"'$uuid'"*) ;;
       "@as []" | "[]") gsettings set org.gnome.shell enabled-extensions "['$uuid']" && echo changed ;;
       *) gsettings set org.gnome.shell enabled-extensions "\${enabled%]}, '$uuid']" && echo changed ;;
     esac
     [ "$(gsettings get org.gnome.shell disable-user-extensions)" = true ] && gsettings set org.gnome.shell disable-user-extensions false && echo changed
     exit 0`,
    "installing the zones helper",
  );
  return out.includes("changed");
}

/** The test scripts (vmtest/guest), replacing the previous run's. */
export async function sendGuestScripts(guest: Guest, app: string): Promise<void> {
  await guest.ok(`rm -rf ${REMOTE}/guest`);
  await guest.send(join(app, "vmtest", "guest"), ["."], `${REMOTE}/guest`);
}

/**
 * The settings every test starts from: the startup animation off, and the layout the tests click.
 * The app fills in its defaults for everything a settings file leaves out.
 *
 * The animation is off because the desktop tests need the island interactive from the first
 * second; it has its own unit tests. The glance spots are the app's defaults
 * (crates/ain/src/config.rs, `default_layout`): a layout is only read when it is whole. The tabs
 * are the order guest/lib.sh's TABS expects, then the widgets it doesn't click: with ten in the
 * bar, those four are behind the More tab. `seen` names every widget placed: one a settings file
 * doesn't say it knows is new to it, and the app puts it where its default layout has it,
 * whatever the tabs say.
 */
const TABS = ["media", "clock", "timer", "volume", "clipboard", "stats", "privacy", "dictation", "tts", "persona", "transcript", "spelling", "cockpit", "notifications"];
const TEST_SETTINGS = {
  general: { greeting: "none" },
  seen: [...TABS, "screenshot", "palette", "zones"],
  layout: {
    glance: { left: ["clock"], right: ["dictation", "transcript", "tts", "spelling", "persona", "cockpit", "volume", "privacy", "timer", "media", "stats"] },
    tabs: TABS,
  },
};

export async function sendTestSettings(guest: Guest): Promise<void> {
  const json = JSON.stringify(TEST_SETTINGS, null, 2);
  const r = await guest.exec(`cat > ${REMOTE}/guest/settings.test.json`, { input: json });
  if (r.code !== 0) throw new Error(`sending the test settings failed: ${r.stderr.trim()}`);
}

export async function ensureCmake(guest: Guest, host: Host): Promise<void> {
  const r = await guest.sh(`${ENV} command -v cmake`);
  if (r.code === 0) return;
  const tarball = await host.cmake();
  await guest.upload(tarball, `/tmp/${basename(tarball)}`);
  await guest.ok(
    `mkdir -p ~/.local/opt ~/.local/bin && tar -xzf /tmp/${basename(tarball)} -C ~/.local/opt &&
     ln -sf ~/.local/opt/${basename(tarball, ".tar.gz")}/bin/cmake ~/.local/bin/cmake && rm /tmp/${basename(tarball)}`,
    "installing CMake",
  );
}

/** Where a pinned Rust toolchain is installed on the guest. */
const rustHome = (version: string) => `$HOME/.local/opt/rust-${version}`;

/**
 * The Rust toolchain the revision pins, installed for the desktop user from the release's own
 * installers: the template's toolchain is whatever was stable when it was made, and a guest can't
 * be counted on to fetch another. Kept between runs; one version per folder.
 */
export async function ensureRust(guest: Guest, host: Host, version: string): Promise<boolean> {
  const home = rustHome(version);
  const have = await guest.sh(`[ "$(${home}/bin/rustc --version 2>/dev/null | cut -d' ' -f2)" = ${version} ] && [ -x ${home}/bin/cargo ] && ls ${home}/lib/rustlib/x86_64-unknown-linux-gnu/lib/libstd-*.rlib >/dev/null 2>&1`);
  if (have.code === 0) return false;
  const tarballs = await host.rust(version);
  // Not /tmp: it is memory on Fedora, and the compiler's archive unpacks to several hundred MB.
  const tmp = `${REMOTE}/tmp-rust`;
  await guest.ok(`rm -rf ${tmp} ${home} && mkdir -p ${tmp}`);
  for (const tarball of tarballs) {
    const name = basename(tarball);
    // `upload` quotes its path, so no ~: relative to the home folder SSH starts in.
    await guest.upload(tarball, `${tmp.replace("~/", "")}/${name}`);
    await guest.ok(
      `cd ${tmp} && tar -xJf ${name} && rm ${name} &&
       ./${basename(name, ".tar.xz")}/install.sh --prefix=${home} --disable-ldconfig >/dev/null && rm -rf ./${basename(name, ".tar.xz")}`,
      `installing ${name}`,
    );
  }
  await guest.ok(`rm -rf ${tmp} && ${home}/bin/rustc --version && ${home}/bin/cargo --version`, "checking the Rust toolchain");
  return true;
}

/** Brings the guest's vendor folder to the stage's crates, sending only those it lacks. Returns how many were sent. */
export async function syncVendor(guest: Guest, host: Host, vendor: Vendor, name: string): Promise<number> {
  const have = JSON.parse(await guest.ok(`python3 ${REMOTE}/guest/vendor-sums.py ${REMOTE}/vendor`, "listing crates")) as Record<string, string>;
  const safe = (n: string) => /^[\w.+-]+$/.test(n);
  const stale = Object.keys(have).filter((n) => safe(n) && vendor.crates.get(n) !== have[n]);
  const missing = [...vendor.crates.keys()].filter((n) => have[n] !== vendor.crates.get(n));
  if (stale.length) await guest.ok(`cd ${REMOTE}/vendor && rm -rf -- ${stale.join(" ")}`, "removing old crates");
  if (missing.length) {
    const list = join(host.cache, `send-${name}.txt`);
    writeFileSync(list, missing.join("\n") + "\n");
    await guest.send(vendor.dir, { list }, `${REMOTE}/vendor`);
  }
  return missing.length;
}

/** The staged source, replacing the previous run's. */
export async function sendSource(guest: Guest, stage: Stage): Promise<void> {
  await guest.ok(`rm -rf ${REMOTE}/src`);
  await guest.send(stage.app, ["."], `${REMOTE}/src`, ["./node_modules", "./target", "./vmtest/.cache", "./vmtest/results"]);
}

/**
 * A release build with the vendored crates and no network: sherpa-onnx's libraries come from the
 * source's own vendor/sherpa-onnx. Built in the guest's own target folder, kept between runs: it
 * holds the dependencies already built. Returns the build's output.
 */
export async function build(guest: Guest, rust?: string): Promise<string> {
  const toolchain = rust ? `export PATH=${rustHome(rust)}/bin:$PATH RUSTC=${rustHome(rust)}/bin/rustc` : "";
  const script = `${ENV}
${toolchain}
set -o pipefail
target=$HOME/vmtest/target
export CARGO_TARGET_DIR=$target
# Libraries the template has without their development package: the linker wants the plain
# lib<name>.so name, which only that package brings. A folder of our own gives it.
libs=$HOME/vmtest/syslibs
mkdir -p "$libs"
for name in xkbcommon-x11 xkbcommon vulkan; do
  [ -e "/usr/lib64/lib$name.so" ] && continue
  so=$(ls /usr/lib64/lib$name.so.[0-9] 2>/dev/null | head -1)
  [ -n "$so" ] && ln -sf "$so" "$libs/lib$name.so"
done
export LIBRARY_PATH=$libs\${LIBRARY_PATH:+:$LIBRARY_PATH}
cd ${REMOTE}/src
# A compiler at work on GPUI takes well over a gigabyte: as many at once as the memory holds, or
# the build swaps itself to a halt on a test VM's 4 GB.
jobs=$(awk '/MemTotal/ { print int($2 / 1500000) }' /proc/meminfo)
[ "$jobs" -ge 1 ] || jobs=1
[ "$jobs" -le "$(nproc)" ] || jobs=$(nproc)
cargo build --release --locked --offline -p ain -j "$jobs" \\
  --config 'source.crates-io.replace-with="vendored"' \\
  --config "source.vendored.directory=\\"$HOME/vmtest/vendor\\"" 2>&1 | grep -vE '^\\s+(Compiling|Downloaded|Checking) '
status=\${PIPESTATUS[0]}
[ "$status" = 0 ] && install -m755 "$target/release/ain" ${REMOTE}/ain
# The app's resources beside the binary, where it looks for them when it isn't installed.
[ "$status" = 0 ] && [ -d crates/ain/resources ] && cp -r crates/ain/resources/. ${REMOTE}/
exit "$status"`;
  const r = await guest.sh(script);
  const out = r.stdout.toString("utf8") + r.stderr;
  if (r.code !== 0) throw new Error(`build failed\n${out.trim().split("\n").slice(-40).join("\n")}`);
  return out;
}
