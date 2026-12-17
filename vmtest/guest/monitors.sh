#!/usr/bin/env bash
# AiN on a desktop with several monitors, for the guest to try without a second display.
#
#   monitors.sh [--monitors 1600x900,1280x720] [--settings JSON] [--command overview.show]
#               [--bin PATH] [--wait SECONDS] [--shot FILE.png] [--env NAME=VALUE]...
#
# Starts a throw-away GNOME Shell with one virtual monitor per size (`gnome-shell --headless
# --virtual-monitor`), on its own D-Bus and its own Wayland socket, so the user's session is not
# touched; runs AiN in it as it runs on a GNOME desktop (through XWayland: GNOME has no
# layer-shell), with an isolated AIN_HOME; asks the shell where every window went; prints
#
#   MONITOR <index> <x> <y> <width> <height>
#   WINDOW  <x11 class> <x> <y> <width> <height> <monitor index>
#
# and stops everything it started. `--shot` also saves the shell's picture of all monitors (the
# desktop of the test shell only, nothing of the user's).
#
# Needs `dbus-run-session` (Fedora: `dnf install dbus-daemon`) and GNOME Shell. Exit status 2 when
# it can't run, with an `ERROR` line saying why; the checks in tests/99-monitors.sh read the output.

set -u

MONITORS=1600x900,1280x720 SETTINGS='' COMMAND=overview.show BIN=${BIN:-$HOME/vmtest/ain} WAIT=9 SHOT=''
ENVS=()
while [ $# -gt 0 ]; do
  case $1 in
    --monitors) MONITORS=$2 ;;
    --settings) SETTINGS=$2 ;;
    --command) COMMAND=$2 ;;
    --bin) BIN=$2 ;;
    --wait) WAIT=$2 ;;
    --shot) SHOT=$2 ;;
    --env) ENVS+=("$2") ;;
    *) echo "ERROR unknown option $1"; exit 2 ;;
  esac
  shift 2 || { echo "ERROR $1 needs a value"; exit 2; }
done

RT=/run/user/$(id -u)
NAME=vmtest-monitors
fail() { echo "ERROR $*"; exit 2; }
command -v dbus-run-session >/dev/null || fail "dbus-run-session is missing: dnf install dbus-daemon"
command -v gnome-shell >/dev/null || fail "gnome-shell is missing"
[ -x "$BIN" ] || fail "no AiN binary at $BIN (--bin)"

home=$(mktemp -d /tmp/ain-monitors.XXXXXX)
# Made before the shell starts: the authority files made since are its own.
started=$(mktemp /tmp/ain-monitors-started.XXXXXX)
stop() {
  systemctl --user stop "$NAME-ain" "$NAME-shell" 2>/dev/null
  systemctl --user reset-failed "$NAME-ain" "$NAME-shell" 2>/dev/null
  # The shell's XWayland authority files outlive it, and lib.sh's tests would find them: remove
  # those made since it started (the real session's is older), except any a running Xwayland uses.
  keep=$(pgrep -a -x Xwayland | sed -n 's/.*-auth \([^ ]*\).*/\1/p')
  while read -r f; do
    grep -qxF "$f" <<<"$keep" || rm -f "$f"
  done < <(find "$RT" -maxdepth 1 -name '.mutter-Xwaylandauth.*' -newer "$started" 2>/dev/null)
  # The shell's Wayland socket and its lock stay behind it as well.
  rm -f "$RT/$NAME" "$RT/$NAME.lock"
  rm -rf "$home" "$started"
}
trap stop EXIT
stop_old() { systemctl --user stop "$NAME-ain" "$NAME-shell" 2>/dev/null; sleep 1; }
stop_old

shell_args=()
IFS=, read -ra sizes <<<"$MONITORS"
for size in "${sizes[@]}"; do shell_args+=(--virtual-monitor "$size"); done

# The shell, as a user unit: its D-Bus session is its own; WAYLAND_DISPLAY and DISPLAY of the real
# session must not reach it (it would try to nest in them), and its settings (dconf) are its own too:
# nothing the test does reaches the user's.
systemd-run --user --quiet --unit="$NAME-shell" --collect \
  env -u WAYLAND_DISPLAY -u DISPLAY XDG_RUNTIME_DIR="$RT" XDG_CONFIG_HOME="$home/xdg" \
  dbus-run-session -- gnome-shell --headless --wayland --wayland-display="$NAME" --unsafe-mode "${shell_args[@]}" \
  || fail "could not start the test shell"

pid=''
for _ in $(seq 1 60); do
  pid=$(pgrep -u "$(id -u)" -f "^gnome-shell --headless --wayland --wayland-display=$NAME" | head -1)
  [ -n "$pid" ] && [ -S "$RT/$NAME" ] && break
  sleep 0.5
done
[ -n "$pid" ] || fail "the test shell did not start (journalctl --user -u $NAME-shell)"
bus=$(tr '\0' '\n' </proc/"$pid"/environ | sed -n 's/^DBUS_SESSION_BUS_ADDRESS=//p')
[ -n "$bus" ] || fail "the test shell has no session bus"

# A shell with no history greets with "Welcome to Fedora" and its tour, over everything the app
# shows: the tour is marked as seen (the shell checks as it settles, so this goes first).
DBUS_SESSION_BUS_ADDRESS=$bus XDG_CONFIG_HOME="$home/xdg" dconf write /org/gnome/shell/welcome-dialog-last-shown-version "'99.0'"

js() {
  DBUS_SESSION_BUS_ADDRESS=$bus gdbus call --session --dest org.gnome.Shell \
    --object-path /org/gnome/Shell --method org.gnome.Shell.Eval "$1" 2>&1
}
ready=''
for _ in $(seq 1 60); do
  [[ $(js 1) == "(true,"* ]] && { ready=1; break; }
  sleep 0.5
done
[ -n "$ready" ] || fail "the test shell does not answer Eval (is --unsafe-mode refused?)"

# Its own XWayland. Mutter starts it when the first X11 client connects, so there is no process to
# find yet: the display's name is in the shell's journal, and the authority file is the one made
# since this shell started (the real session's is older).
display=''
for _ in $(seq 1 60); do
  display=$(journalctl --user --no-pager -o cat -u "$NAME-shell" | sed -n 's/.*Using public X11 display \(:[0-9][0-9]*\).*/\1/p' | tail -1)
  [ -n "$display" ] && break
  sleep 0.5
done
auth=$(find "$RT" -maxdepth 1 -name '.mutter-Xwaylandauth.*' -newer "$started" 2>/dev/null | head -1)
[ -n "$display" ] && [ -n "$auth" ] || fail "the test shell has no X11 display (display='$display' auth='$auth')"

# The portal's dialog "Add Keyboard Shortcuts" would take the focus from the overview and close it:
# the shortcuts this build binds are granted beforehand, as the other tests do (see lib.sh).
grants=$(dirname "$0")/shortcuts.dconf
[ -f "$grants" ] && DBUS_SESSION_BUS_ADDRESS=$bus XDG_CONFIG_HOME="$home/xdg" dconf load /org/gnome/settings-daemon/global-shortcuts/ <"$grants"

if [ -n "$SETTINGS" ]; then
  mkdir -p "$home/config"
  printf '%s' "$SETTINGS" >"$home/config/settings.json"
fi

env_args=(
  "--setenv=XDG_RUNTIME_DIR=$RT" "--setenv=WAYLAND_DISPLAY=$NAME" "--setenv=DISPLAY=$display"
  "--setenv=XAUTHORITY=$auth" "--setenv=XDG_CURRENT_DESKTOP=GNOME" "--setenv=XDG_SESSION_TYPE=wayland"
  "--setenv=DBUS_SESSION_BUS_ADDRESS=$bus" "--setenv=AIN_HOME=$home" "--setenv=AIN_TRY_COMMAND=$COMMAND"
)
for e in "${ENVS[@]}"; do env_args+=("--setenv=$e"); done
systemd-run --user --quiet --unit="$NAME-ain" --collect "${env_args[@]}" "$BIN" || fail "could not start AiN"

sleep "$WAIT"
systemctl --user is-active --quiet "$NAME-ain" || {
  journalctl --user --no-pager -o cat -u "$NAME-ain" | tail -5 | sed 's/^/LOG /'
  fail "AiN is not running after ${WAIT}s"
}

# GNOME Shell opens on its Activities view, over every window.
js 'Main.overview.hide()' >/dev/null
sleep 1
# The backticks are JavaScript's template strings, for the shell's side to expand.
# shellcheck disable=SC2016
out=$(js 'JSON.stringify(
  Main.layoutManager.monitors.map(m => `MONITOR ${m.index} ${m.x} ${m.y} ${m.width} ${m.height}`)
  .concat(global.get_window_actors().map(a => { const w = a.meta_window, r = w.get_frame_rect();
    return `WINDOW ${w.get_wm_class()} ${r.x} ${r.y} ${r.width} ${r.height} ${w.get_monitor()}`; })).join(";"))')
[[ $out == "(true,"* ]] || fail "the shell could not list its windows: $out"
# `(true, '"MONITOR …;WINDOW …"')`: the value, quoted once by the script and once by Eval.
out=${out#*\'}
out=${out%\'*}
out=${out//\\/}
out=${out//\"/}
echo "${out//;/$'\n'}"

if [ -n "$SHOT" ]; then
  DBUS_SESSION_BUS_ADDRESS=$bus gdbus call --session --dest org.gnome.Shell.Screenshot \
    --object-path /org/gnome/Shell/Screenshot --method org.gnome.Shell.Screenshot.Screenshot \
    false false "$SHOT" >/dev/null || echo "ERROR no screenshot"
fi
