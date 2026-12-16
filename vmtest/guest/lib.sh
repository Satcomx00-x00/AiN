# shellcheck shell=bash disable=SC2016  # check/wait_for evaluate their single-quoted conditions later
# Helpers for the tests in tests/, sourced by run.sh in the auto-login GNOME (Wayland) session.
#
# A test prints one line per result, which the runner collects:
#   PASS <id> <what>
#   FAIL <id> <what> (<detail>)
#   LOOK <id> <what> [<shot>]     to be judged on a screenshot
# and gets a screenshot of the VM's screen with `shot <name>`.
#
# AiN is an X11 client (XWayland) on GNOME, so xdotool can read its windows; the pointer and keys go
# through uinput (guest/ain-pointer.c, ydotool), as a real mouse and keyboard would.
#
# The app is native (GPUI): its windows have no titles but Settings', so they are told apart by
# what they are (`window_role`): the island's window is one fixed, see-through canvas at the top
# centre of the screen whose input shape follows the pill; the popup, the toasts and the overlays
# each have their own size and place.

XDG_RUNTIME_DIR=/run/user/$(id -u)
# The authority file of the Xwayland serving :0: the runtime folder can hold others (a nested or
# headless shell's, monitors.sh), and the first one found is not necessarily this session's.
XAUTHORITY=$(pgrep -a -x Xwayland | sed -n 's/^[0-9]* [^ ]* :0 .*-auth \([^ ]*\).*/\1/p' | head -1)
[ -n "$XAUTHORITY" ] || XAUTHORITY=$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -name ".mutter-Xwaylandauth.*" 2>/dev/null | head -1)
export XDG_RUNTIME_DIR XAUTHORITY WAYLAND_DISPLAY=wayland-0 DISPLAY=:0 DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus
# ydotool's client looks for the daemon's socket in the runtime folder; templates and the dev VM
# run `ydotoold --socket-path=$XDG_RUNTIME_DIR/.ydotool_socket` for the desktop user.
export YDOTOOL_SOCKET=$XDG_RUNTIME_DIR/.ydotool_socket
# BIN: the app under test; overridable to try a build without replacing the runner's.
BIN=${BIN:-~/vmtest/ain}
UNIT=vmtest-ain
# The X11 class of every window of the app: its application id (`app_id` in the window options).
# shellcheck disable=SC2034  # used by the tests
APP_CLASS=dev.satcom.ain
APP_CLASS_RE='^dev[.]satcom[.]ain$'
read -r SW SH < <(xdotool getdisplaygeometry)

# The Gtk clipboard helpers need PyGObject; a mise-installed python may lack it, the system one has it.
PYTHON=$(for p in /usr/bin/python3 python3; do "$p" -c 'import gi' 2>/dev/null && { echo "$p"; break; }; done)
PYTHON=${PYTHON:-python3}

# ---------- results ----------

# check ID WHAT CONDITION [DETAIL]: CONDITION is evaluated; DETAIL says why, on failure.
check() {
  if eval "$3"; then echo "PASS $1 $2"; else echo "FAIL $1 $2 (${4:-})"; fi
}
# skip ID WHAT WHY: a check that can't apply on this target (not a failure, not a pass).
skip() { echo "SKIP $1 $2 ($3)"; }
# look ID WHAT SHOT: a result only a screenshot shows (taken with `shot SHOT` just before).
look() { echo "LOOK $1 $2 [$3]"; }
# shot NAME: the runner saves the VM's screen as NAME.png, then lets the test go on.
shot() {
  echo "@@shot $1"
  read -r _ <&3 || true
}
# wait_for SECONDS CONDITION: polls CONDITION; fails if it isn't true in time.
wait_for() {
  local end=$((SECONDS + $1))
  until eval "$2"; do
    [ "$SECONDS" -ge "$end" ] && return 1
    sleep 0.2
  done
}
# metric ID NAME VALUE: a number the run keeps, shown in the summary's Metrics table.
metric() { echo "METRIC $1 $2 $3"; }
# resources PID: sets RSS_KB, FD_COUNT and THREAD_COUNT for that process, and CGROUP_MB and
# PROCESS_COUNT for the app's whole systemd cgroup (any helper process it starts included).
resources() {
  RSS_KB=$(awk '/^VmRSS:/ {print $2}' "/proc/$1/status" 2>/dev/null)
  FD_COUNT=$(find "/proc/$1/fd" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l)
  THREAD_COUNT=$(find "/proc/$1/task" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l)
  RSS_KB=${RSS_KB:-0} FD_COUNT=${FD_COUNT:-0} THREAD_COUNT=${THREAD_COUNT:-0}
  CGROUP_MB=$(systemctl --user show -p MemoryCurrent --value "$UNIT" 2>/dev/null)
  case "$CGROUP_MB" in
    '' | *[!0-9]*) CGROUP_MB=0 ;;
    *) CGROUP_MB=$((CGROUP_MB / 1048576)) ;;
  esac
  local cg
  cg=$(systemctl --user show -p ControlGroup --value "$UNIT" 2>/dev/null)
  PROCESS_COUNT=$(wc -l <"/sys/fs/cgroup$cg/cgroup.procs" 2>/dev/null)
  PROCESS_COUNT=${PROCESS_COUNT:-0}
}
# grew ID WHAT NOW BASE MAX: passes while NOW - BASE stays within MAX.
grew() {
  local delta=$(($3 - $4))
  check "$1" "$2" "[ $delta -le $5 ]" "before=$4 now=$3 delta=$delta max=$5"
}

# ---------- the app ----------

app_running() { [ "$(systemctl --user is-active "$UNIT" 2>/dev/null)" = active ]; }
app_pid() { systemctl --user show -p MainPID --value "$UNIT" 2>/dev/null; }
# What the app printed since it was last started.
app_log() { journalctl --user --no-pager -o cat _SYSTEMD_INVOCATION_ID="$(systemctl --user show -p InvocationID --value "$UNIT")"; }

# The sizes the app's windows are told apart by, in logical pixels (the test VMs' screens are not
# scaled). Follow the source when it changes: the island's canvas (crates/ain/src/island/mod.rs
# CANVAS; island/bubbles.rs widens it, up to the screen's width, for the bubbles beside the pill),
# the open panel's width (geometry.rs EXPANDED), the popup (surfaces/popup.rs SIZE), the toasts'
# window (surfaces/toasts.rs WIDTH).
ISLAND_W=840 ISLAND_H=404 PANEL_W=420 POPUP_W=460 POPUP_H=440 TOASTS_W=324

# app_xids: the app's visible X11 windows, whatever they are.
app_xids() { xdotool search --onlyvisible --class "$APP_CLASS_RE" 2>/dev/null; }
# wgeom WINDOW: sets WX WY WW WH to the window's own place and size on screen.
wgeom() {
  # shellcheck disable=SC2034  # xdotool's --shell output sets them all
  local X Y WIDTH HEIGHT SCREEN WINDOW
  [ -n "$1" ] || return 1
  eval "$(xdotool getwindowgeometry --shell "$1" 2>/dev/null)" || return 1
  [ -n "$WIDTH" ] || return 1
  WX=$X WY=$Y WW=$WIDTH WH=$HEIGHT
}
# window_role WINDOW: what a window of the app is: island, settings, popup, toasts, cover (an
# overlay over a whole screen or its work area: the zones picker, the capture editor) or other.
window_role() {
  local WX WY WW WH
  wgeom "$1" || { echo gone; return 1; }
  if [ "$(xdotool getwindowname "$1" 2>/dev/null)" = "AiN settings" ]; then echo settings
  elif [ "$WW" -ge "$ISLAND_W" ] && [ "$WH" = "$ISLAND_H" ]; then echo island
  elif [ "$WW" = "$POPUP_W" ] && [ "$WH" = "$POPUP_H" ]; then echo popup
  elif [ "$WW" -ge $((SW - 2)) ] && [ "$WH" -ge $((SH * 3 / 4)) ]; then echo cover
  elif [ "$WW" = "$TOASTS_W" ]; then echo toasts
  else echo other; fi
}

# The island: the app's window that is its canvas. A window can be briefly unmapped while GNOME
# switches views (the overview hides it): wait a moment for it.
island() {
  local w i
  for i in 1 2 3 4 5; do
    for w in $(app_xids); do
      [ "$(window_role "$w")" = island ] && { echo "$w"; return 0; }
    done
    sleep 0.2
  done
  return 1
}

# GNOME opens its overview at login, over everything: back to the desktop.
overview_active() {
  gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell \
    --method org.freedesktop.DBus.Properties.Get org.gnome.Shell OverviewActive 2>/dev/null | grep -q true
}
# screen_locked: the lock screen is up, so the pointer and keys would go there, not to the app.
screen_locked() {
  gdbus call --session --dest org.gnome.ScreenSaver --object-path /org/gnome/ScreenSaver \
    --method org.gnome.ScreenSaver.GetActive 2>/dev/null | grep -q true
}
leave_overview() {
  overview_active || return 0
  ydotool key 1:1 1:0 >/dev/null # Esc
  wait_for 5 '! overview_active'
}

# Starts the app as the user's session would, and waits for the island to be laid out: its window
# up, its input shaped to the folded pill. APP_ENV (an array of NAME=VALUE) is set for the app:
# the development hooks of the README (AIN_TRY_COMMAND, AIN_TRY_TAB, AIN_TRY_SETTINGS…).
APP_ENV=()
#
# The guests are meant to be offline (README), and the tests count on it: an install that can't
# work must say why. On a network that does reach the internet the app is started as if it
# didn't: every address it or the tools it runs (uv, pip) would fetch from is a closed local port,
# so nothing is ever downloaded, an update, a model or PersonaPlex's gigabytes.
NOWHERE=http://127.0.0.1:9
OFFLINE_ENV=(
  "AIN_GITHUB_URL=$NOWHERE" "AIN_GITHUB_RAW_URL=$NOWHERE" "AIN_STORE_URL=$NOWHERE/store.yaml" "AIN_HF_URL=$NOWHERE"
  "AIN_TTS_MODELS_URL=$NOWHERE" "AIN_TORCH_INDEX_URL=$NOWHERE" "HF_ENDPOINT=$NOWHERE" "UV_INDEX_URL=$NOWHERE"
  "UV_DEFAULT_INDEX=$NOWHERE" "UV_OFFLINE=1" "PIP_INDEX_URL=$NOWHERE" "http_proxy=$NOWHERE" "https_proxy=$NOWHERE"
  "HTTP_PROXY=$NOWHERE" "HTTPS_PROXY=$NOWHERE" "all_proxy=$NOWHERE" "ALL_PROXY=$NOWHERE"
)
launch_app() {
  local e env=()
  leave_overview
  for e in "${OFFLINE_ENV[@]}" "${APP_ENV[@]}"; do env+=("--setenv=$e"); done
  systemd-run --user --unit="$UNIT" --collect "${env[@]}" "$BIN" >/dev/null 2>&1
  # AIN_TRY_TAB holds the island open: there is no folded pill to wait for.
  if [[ " ${APP_ENV[*]} " == *" AIN_TRY_TAB="* ]]; then
    wait_for 60 'w=$(island) && [ -n "$w" ] && is_open "$w"'
  else
    wait_for 60 'w=$(island) && [ -n "$w" ] && is_folded "$w"'
  fi
  sleep 1
  answer_shortcuts_dialog
}
# answer_shortcuts_dialog: the GlobalShortcuts portal shows gnome-control-center's "Add Keyboard
# Shortcuts" dialog on the first bind of shortcuts the desktop hasn't stored yet. It is a Wayland
# window, so xdotool can't see it; it covers the island until answered. Its _Add button's mnemonic
# works here, but not on every gnome-control-center: then click the header's right end. Once the
# shortcuts are stored the dialog doesn't come back (until reset_shortcut_grant forgets them).
answer_shortcuts_dialog() {
  local i x y top
  grant_dconf && return 0
  # The pointer first: on GNOME 50 the dialog opens at the top centre of the screen, its Add button
  # at the right end of its header, half under the pill; Enter there edits the first shortcut
  # instead of adding them all. The click lands right of the pill's input, on the button.
  if pointer_ready; then
    for top in 22 44; do
      for x in $((SW / 2 + 226)) $((SW / 2 + 210)); do
        pointer_move "$x" "$top"
        sleep 0.2
        pointer_click
        sleep 1
        grant_dconf && return 0
      done
    done
  fi
  for i in 1 2 3; do
    chord "$KEY_A" "$KEY_ALT"
    sleep 1.2
    grant_dconf && return 0
    keys "$KEY_ENTER"
    sleep 1.2
    grant_dconf && return 0
    # What Enter may have opened instead (the shortcut editor of a row).
    keys "$KEY_ESC"
    sleep 0.5
    keys "$KEY_TAB"; sleep 0.2; keys "$KEY_ENTER"
    sleep 1.2
    grant_dconf && return 0
    keys "$KEY_ESC"
    sleep 0.5
  done
  # No portal at all: the app logged why, and there is no dialog to click.
  app_log | grep -q "ain: shortcut for " && return 1
  if pointer_ready; then
    for top in 20 40 60 80 $((SH / 2 - 370)) $((SH / 2 - 350)) $((SH / 2 - 330)) $((SH / 2 - 310)); do
      [ "$top" -lt 0 ] && continue
      for x in $((SW / 2 + 200)) $((SW / 2 + 225)) $((SW / 2 + 250)) $((SW / 2 + 275)) $((SW / 2 + 300)); do
        pointer_move "$x" "$top"
        sleep 0.15
        pointer_click
        sleep 0.8
        grant_dconf && return 0
      done
    done
  fi
  return 1
}
# The GlobalShortcuts grant. A remembered grant makes the portal answer BindShortcuts without its
# dialog. That is what the tests want: the dialog is a Wayland window above the island, covering it
# until someone clicks Add, and its mnemonics/position vary with gnome-control-center. guest/
# shortcuts.dconf holds the defaults this build binds, so the provider sees nothing new and the
# portal binds them straight away. The runner restores the desktop's own grant after the run.
reset_shortcut_grant() {
  dconf reset -f /org/gnome/settings-daemon/global-shortcuts/ 2>/dev/null || true
}
seed_shortcut_grant() {
  reset_shortcut_grant
  [ -f ~/vmtest/guest/shortcuts.dconf ] && dconf load /org/gnome/settings-daemon/global-shortcuts/ < ~/vmtest/guest/shortcuts.dconf 2>/dev/null
}
stop_app() {
  systemctl --user stop "$UNIT" 2>/dev/null
  systemctl --user reset-failed "$UNIT" 2>/dev/null
}
# Starts the app from its default settings (its stored data removed, models kept).
start_app() {
  leave_overview
  # GNOME's calendar / notifications panel is a Wayland surface above the island: XWayland doesn't
  # see it, so the tests would aim at the island and the panel would take the click. Esc closes it.
  keys "$KEY_ESC"
  sleep 0.3
  stop_app
  seed_shortcut_grant
  rm -rf ~/.config/dev.satcom.ain ~/.cache/dev.satcom.ain
  # The test settings (the runner writes them: the startup animation off, the tabs the tests
  # click), with SETTINGS_EXTRA (JSON) merged over them when a test wants something else.
  mkdir -p ~/.config/dev.satcom.ain
  "$PYTHON" - ~/vmtest/guest/settings.test.json "${SETTINGS_EXTRA:-}" > ~/.config/dev.satcom.ain/settings.json <<'PY'
import json, sys
def merge(a, b):
    for k, v in b.items():
        a[k] = merge(a[k], v) if isinstance(v, dict) and isinstance(a.get(k), dict) else v
    return a
try:
    base = json.load(open(sys.argv[1]))
except OSError:
    base = {}
print(json.dumps(merge(base, json.loads(sys.argv[2] or "{}")), indent=2))
PY
  # Its data too, but for the downloaded models: they're big, and sent from the host (no internet).
  find ~/.local/share/dev.satcom.ain -mindepth 1 -maxdepth 1 ! -name models -exec rm -rf {} + 2>/dev/null
  launch_app
}
# restart_app: the app again with the settings it has, as a user would (no wipe).
restart_app() { stop_app; seed_shortcut_grant; launch_app; }
ensure_app() { { app_running && [ -n "$(island)" ]; } || start_app; }
app_alive() { app_running && [ -n "$(island)" ]; }

# ---------- the pointer and the island ----------

# shape_rects WINDOW: the rectangles of WINDOW's X11 input shape, one "X Y WIDTH HEIGHT" a line,
# from the window's top left, as the X server keeps them: in bands from the top down, so parts
# that touch or overlap come back cut differently than the app set them. A window that takes no
# input at all prints nothing; one that was never shaped prints its whole area.
shape_rects() {
  "$PYTHON" -c "
import ctypes, sys
x11, xext = ctypes.CDLL('libX11.so.6'), ctypes.CDLL('libXext.so.6')
class Rect(ctypes.Structure): _fields_ = [('x', ctypes.c_short), ('y', ctypes.c_short), ('w', ctypes.c_ushort), ('h', ctypes.c_ushort)]
x11.XOpenDisplay.restype = ctypes.c_void_p
xext.XShapeGetRectangles.restype = ctypes.POINTER(Rect)
xext.XShapeGetRectangles.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_int)]
d, n, order = x11.XOpenDisplay(None), ctypes.c_int(), ctypes.c_int()
r = xext.XShapeGetRectangles(d, int(sys.argv[1]), 2, ctypes.byref(n), ctypes.byref(order))  # ShapeInput
for i in range(n.value): print(r[i].x, r[i].y, r[i].w, r[i].h)" "$1" 2>/dev/null
}
# geom WINDOW: sets X Y WIDTH HEIGHT to the part of WINDOW that takes input (its X11 input shape's
# bounds), on screen; 0 0 when it takes none. The island's window keeps one size: its input
# follows the pill, and the notification bubbles around it.
geom() {
  local WX WY WW WH
  wgeom "$1" || return 1
  read -r X Y WIDTH HEIGHT < <(shape_rects "$1" | awk '
    NR == 1 { l = $1; t = $2; r = $1 + $3; b = $2 + $4 }
    { if ($1 < l) l = $1; if ($2 < t) t = $2; if ($1 + $3 > r) r = $1 + $3; if ($2 + $4 > b) b = $2 + $4 }
    END { if (NR) print l, t, r - l, b - t; else print 0, 0, 0, 0 }')
  X=$((WX + X)) Y=$((WY + Y))
}
under() { xdotool getmouselocation --shell | sed -n 's/^WINDOW=//p'; }
# unmanaged WINDOW: whether the window manager leaves the window alone (X11's override-redirect):
# GNOME then keeps it above its own windows, on every workspace, and lists it nowhere.
unmanaged() {
  "$PYTHON" -c "
import ctypes, sys
x11 = ctypes.CDLL('libX11.so.6')
class Attributes(ctypes.Structure):
    _fields_ = [(n, ctypes.c_int) for n in ('x', 'y', 'width', 'height', 'border_width', 'depth')] + [
        ('visual', ctypes.c_void_p), ('root', ctypes.c_ulong), ('klass', ctypes.c_int), ('bit_gravity', ctypes.c_int),
        ('win_gravity', ctypes.c_int), ('backing_store', ctypes.c_int), ('backing_planes', ctypes.c_ulong),
        ('backing_pixel', ctypes.c_ulong), ('save_under', ctypes.c_int), ('colormap', ctypes.c_ulong),
        ('map_installed', ctypes.c_int), ('map_state', ctypes.c_int), ('all_event_masks', ctypes.c_long),
        ('your_event_mask', ctypes.c_long), ('do_not_propagate_mask', ctypes.c_long), ('override_redirect', ctypes.c_int),
        ('screen', ctypes.c_void_p)]
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XGetWindowAttributes.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(Attributes)]
a = Attributes()
ok = x11.XGetWindowAttributes(x11.XOpenDisplay(None), int(sys.argv[1]), ctypes.byref(a))
sys.exit(0 if ok and a.override_redirect else 1)" "$1" 2>/dev/null
}

# ---------- the pointer: absolute through uinput ----------
# ydotool moves a relative mouse, which a desktop accelerates: on some machines a long move is
# scaled ~2x and the pointer misses the island. The helper in guest/ain-pointer.c creates an
# absolute uinput pointer instead, read commands from a FIFO, so `move X Y` lands on that pixel.
# It runs as root (only root may create uinput devices) and is installed where a service can
# execute it; when it can't start, the ydotool relative path below is used.
POINTER_FIFO=$XDG_RUNTIME_DIR/ain-pointer.fifo
POINTER_BIN=$HOME/vmtest/ain-pointer
POINTER_SRC=$HOME/vmtest/guest/ain-pointer.c
start_pointer() {
  pointer_ready && return 0
  [ -f "$POINTER_SRC" ] || return 1
  if [ ! -x "$POINTER_BIN" ] || [ "$POINTER_SRC" -nt "$POINTER_BIN" ]; then
    cc -O2 -o "$POINTER_BIN" "$POINTER_SRC" >/dev/null 2>&1 || return 1
  fi
  sudo -n install -m755 "$POINTER_BIN" /usr/local/bin/ain-pointer >/dev/null 2>&1 || return 1
  sudo -n systemctl stop vmtest-pointer >/dev/null 2>&1 || true
  sudo -n systemctl reset-failed vmtest-pointer >/dev/null 2>&1 || true
  rm -f "$POINTER_FIFO"
  sudo -n systemd-run --unit=vmtest-pointer --collect /usr/local/bin/ain-pointer "$POINTER_FIFO" "$(id -u)" "$(id -g)" "$SW" "$SH" >/dev/null 2>&1 || return 1
  wait_for 5 'pointer_ready'
}
stop_pointer() {
  sudo -n systemctl stop vmtest-pointer >/dev/null 2>&1 || true
  sudo -n systemctl reset-failed vmtest-pointer >/dev/null 2>&1 || true
  rm -f "$POINTER_FIFO"
}
# Both the daemon and its FIFO: a FIFO left by a stopped daemon would block a writer forever.
pointer_ready() { [ -p "$POINTER_FIFO" ] && systemctl is-active --quiet vmtest-pointer 2>/dev/null; }
pointer_move() {
  pointer_ready || return 1
  printf 'move %s %s\n' "$1" "$2" | timeout 1 tee "$POINTER_FIFO" >/dev/null 2>&1 || true
}
pointer_click() {
  pointer_ready || return 1
  printf 'click\n' | timeout 1 tee "$POINTER_FIFO" >/dev/null 2>&1 || true
}
# wheel NOTCHES: turns the wheel where the pointer is: down the page when negative, up when
# positive. Only with the absolute pointer (ydotool's wheel isn't the same on every version).
wheel() {
  pointer_ready || return 1
  printf 'wheel %s\n' "$1" | timeout 3 tee "$POINTER_FIFO" >/dev/null 2>&1 || true
  sleep 0.6
}
LAST_X=${LAST_X:-$((SW / 2))}
LAST_Y=${LAST_Y:-$((SH / 2))}

# point X Y: the absolute pointer, with a short glide as a hand moves (the island opens on a
# hover that lasts, not on a jump across it). Falls back to the relative ydotool path.
point() {
  local x=$1 y=$2 i px=${LAST_X:-$((SW / 2))} py=${LAST_Y:-$((SH / 2))}
  if pointer_ready; then
    for i in 1 2 3 4 5; do
      pointer_move $((px + (x - px) * i / 5)) $((py + (y - py) * i / 5))
      sleep 0.03
    done
    LAST_X=$x LAST_Y=$y
    return 0
  fi
  gsettings set org.gnome.desktop.peripherals.mouse accel-profile flat
  ydotool mousemove -x 4000 -y 4000 >/dev/null
  sleep 0.2
  ydotool mousemove -x $(($1 - SW + 1)) -y $(($2 - SH + 1)) >/dev/null
}
click() {
  if pointer_ready; then pointer_click; else ydotool click 0xC0 >/dev/null; fi
}
# Where XWayland last saw the pointer: right while it's over an X11 window (the island), stale elsewhere.
pointer() { xdotool getmouselocation | sed -E 's/^x:([0-9]+) y:([0-9]+).*/\1 \2/'; }
# reach X Y: `point`, then corrected: relative moves can come up short (seen by 180 px). Only for
# a target on an X11 window, where `pointer` is right. The absolute pointer needs no correction.
reach() {
  local i px py
  if pointer_ready; then point "$1" "$2"; return 0; fi
  point "$1" "$2"
  for i in 1 2 3; do
    sleep 0.1
    read -r px py < <(pointer)
    [ "$px" = "$1" ] && [ "$py" = "$2" ] && return 0
    ydotool mousemove -x $(($1 - px)) -y $(($2 - py)) >/dev/null
  done
}
# glide_to X Y: from where the pointer is to X Y, in small steps, as a hand moves. Starts from an
# X11 window (the island), where XWayland knows the pointer's position; within the island, it
# never leaves it (`point` goes by the screen's corner, so the island would fold and reopen).
glide_to() {
  local x=$1 y=$2 i n=10 px=${LAST_X:-$((SW / 2))} py=${LAST_Y:-$((SH / 2))}
  if pointer_ready; then
    for ((i = 1; i <= n; i++)); do
      pointer_move $((px + (x - px) * i / n)) $((py + (y - py) * i / n))
      sleep 0.02
    done
    LAST_X=$x LAST_Y=$y
    return 0
  fi
  read -r px py < <(pointer)
  for ((i = 1; i <= n; i++)); do
    ydotool mousemove -x $((($1 - px) * i / n - ($1 - px) * (i - 1) / n)) -y $((($2 - py) * i / n - ($2 - py) * (i - 1) / n)) >/dev/null
    sleep 0.03
  done
}
# hover_click X Y: onto X Y within the open island, a rest, a click.
hover_click() {
  glide_to "$1" "$2"
  sleep 0.3
  if pointer_ready; then
    pointer_move $(($1 + 1)) "$2"
    sleep 0.05
    pointer_move "$1" "$2"
  else
    ydotool mousemove -x 1 -y 0 >/dev/null
    sleep 0.05
    ydotool mousemove -x -1 -y 0 >/dev/null
  fi
  sleep 0.5
  click
}

# pill WINDOW: sets X Y WIDTH HEIGHT to the pill's own input: the first rectangle of the island's
# input shape, which the X server keeps from the top down, so the notification bubbles under the
# pill don't count. (One that overlaps the pill's margin cuts that rectangle short of the margin.)
pill() {
  local WX WY WW WH
  wgeom "$1" || return 1
  read -r X Y WIDTH HEIGHT < <(shape_rects "$1" | head -1)
  [ -n "$WIDTH" ] || return 1
  X=$((WX + X)) Y=$((WY + Y))
}
# The open panel is 188 px tall and more (the folded row, then the tab's panel); the folded pill
# is 32 px plus the 8 px input margin, whatever its width. Anything under 100 px is folded.
is_open() { pill "$1" && [ "$HEIGHT" -gt 100 ]; }
is_folded() { pill "$1" && [ "$HEIGHT" -gt 0 ] && [ "$HEIGHT" -lt 100 ]; }
# The pointer on the island, which opens; true once it has. The input shape follows the open
# animation, which is slow on software rendering: keep the pointer on the pill and give each
# attempt time.
open_island() {
  local w i cx cy
  w=$(island) || return 1
  [ -n "$w" ] || return 1
  is_open "$w" && return 0
  for _ in 1 2 3; do
    pill "$w" || return 1
    cx=$((X + WIDTH / 2)) cy=$((Y + HEIGHT / 2))
    reach "$cx" "$cy"
    # A hand never stops dead: a few small moves over the pill.
    for i in 1 2 3 4 5; do
      if pointer_ready; then
        pointer_move "$cx" $((cy + 4))
        sleep 0.06
        pointer_move "$cx" "$cy"
      else
        ydotool mousemove -x 0 -y 4 >/dev/null
        sleep 0.06
        ydotool mousemove -x 0 -y -4 >/dev/null
      fi
      sleep 0.06
    done
    wait_for 2 "is_open $w" && return 0
    # A click on the pill opens the island too: what a user does when a hover didn't.
    if pointer_ready; then
      pointer_move "$cx" "$cy"
      sleep 0.2
    fi
    click
    wait_for 4 "is_open $w" && return 0
    # Still folded: a last nudge, then the shape has a little more time to follow.
    if pointer_ready; then
      pointer_move $((cx + 4)) "$cy"
      sleep 0.05
      pointer_move "$cx" "$cy"
    fi
    wait_for 3 "is_open $w" && return 0
  done
  return 1
}
# The island open, a second hover if the first didn't take. A test's clicks then land on the
# island, never on the desktop behind it.
open_island_sure() { open_island || { fold_island; open_island; }; }
# The pointer away, down out of the island as a hand would; true once the island has folded.
# Not a jump: XWayland only sees the pointer over X11 windows, so the island must see it cross its
# window's lower edge (its transparent margin) to know it left.
fold_island() {
  local w i
  w=$(island) || return 1
  [ -n "$w" ] || return 1
  pill "$w" || return 1
  reach $((X + WIDTH / 2)) $((Y + HEIGHT / 2))
  local cx=$((X + WIDTH / 2)) cy=$((Y + HEIGHT / 2))
  if pointer_ready; then
    for i in $(seq 1 30); do
      pointer_move "$cx" $((cy + i * 12))
      sleep 0.02
    done
    LAST_X=$cx LAST_Y=$((cy + 360))
  else
    for i in $(seq 1 30); do
      ydotool mousemove -x 0 -y 12 >/dev/null
      sleep 0.03
    done
  fi
  wait_for 5 "is_folded $w"
}

# The open island's tab bar, left to right; settings.test.json puts these first, in this order.
# Update it when the default layout changes; 30-tabs' screenshots show what each click opened.
TABS=(media clock timer volume clipboard stats privacy dictation tts persona)
# How many tabs the bar holds: ten at most (island/mod.rs MAX_TABS), then one More tab for the
# rest; settings.test.json places fourteen widgets, so the bar shows ten and More.
TAB_SLOTS=11
# The open panel, as crates/ain/src/island/mod.rs lays it out: PANEL_W wide, centered in the
# island's window, under the folded row (32 px at the Normal size). Inside its 16 px padding, a
# 32 px tall head: the tab bar (3 px padding, equal tabs), a 6 px gap, the Settings gear (32 px),
# a 6 px gap, Quit (32 px). Changing the pill's size or the panel's layout changes these.
ROW_H=32 PAD=16 HEAD_H=32 BAR_PAD=3 BUTTON=32 HEAD_GAP=6
# panel_origin: sets PX PY to the open panel's top left on screen (the pill's, at the window's top).
panel_origin() {
  local w WX WY WW WH
  w=$(island) || return 1
  wgeom "$w" || return 1
  PX=$((WX + (WW - PANEL_W) / 2)) PY=$WY
}
# tab_point INDEX: sets TX TY to the middle of that tab of the bar (0 is the first; TAB_SLOTS - 1
# is More when there is one).
tab_point() {
  local bar
  panel_origin || return 1
  bar=$((PANEL_W - 2 * PAD - 2 * (BUTTON + HEAD_GAP) - 2 * BAR_PAD))
  TX=$((PX + PAD + BAR_PAD + ($1 * 2 + 1) * bar / (2 * TAB_SLOTS)))
  TY=$((PY + ROW_H + HEAD_H / 2))
}
# gear_point: sets TX TY to the middle of the Settings gear. Quit is the button right of it: a
# click 38 px too far right ends the app.
gear_point() {
  panel_origin || return 1
  TX=$((PX + PANEL_W - PAD - BUTTON - HEAD_GAP - BUTTON / 2))
  TY=$((PY + ROW_H + HEAD_H / 2))
}

# tab NAME: opens the island and clicks that tab ("more" is the More tab, after the bar's ten).
tab() {
  local i
  if [ "$1" = more ]; then
    i=$((TAB_SLOTS - 1))
  else
    for i in "${!TABS[@]}"; do [ "${TABS[$i]}" = "$1" ] && break; done
    [ "${TABS[$i]}" = "$1" ] || { echo "no tab $1 in TABS" >&2; return 1; }
  fi
  open_island_sure || return 1
  tab_point "$i" || return 1
  hover_click "$TX" "$TY"
  sleep 1
}
# cycle_tabs ROUNDS: opens the island and clicks every tab, then folds it, ROUNDS times.
cycle_tabs() {
  local rounds=${1:-1} r t
  for ((r = 0; r < rounds; r++)); do
    for t in "${TABS[@]}"; do tab "$t" >/dev/null 2>&1 || return 1; done
    fold_island || return 1
  done
}

# ---------- the settings window ----------

# settings_window: the app's settings window (its own X11 window, not the frame GNOME draws
# around it, which carries the same title), when it is on screen.
settings_window() {
  local w
  for w in $(app_xids); do
    [ "$(xdotool getwindowname "$w" 2>/dev/null)" = "AiN settings" ] && { echo "$w"; return 0; }
  done
  return 1
}
settings_shown() { settings_window >/dev/null; }
# How GNOME holds the settings windows that exist: "Iconic" for created but never shown.
settings_state() {
  local s states=""
  for s in $(xdotool search --class "$APP_CLASS_RE" 2>/dev/null); do
    [ "$(xdotool getwindowname "$s" 2>/dev/null)" = "AiN settings" ] || continue
    states+="$(xprop -id "$s" WM_STATE | sed -n 's/.*window state: //p') "
  done
  echo "${states:-no window}"
}
# gear: opens the island and clicks the settings gear.
gear() {
  open_island_sure || return 1
  gear_point || return 1
  hover_click "$TX" "$TY"
}
# cycle_settings ROUNDS: opens Settings with the gear and closes it as a user does, ROUNDS times.
cycle_settings() {
  local rounds=${1:-1} r
  for ((r = 0; r < rounds; r++)); do
    gear || return 1
    wait_for 15 settings_shown || return 1
    settings_close || return 1
  done
}
# Closes the settings windows as their close button does (WM_DELETE_WINDOW), and waits until they're
# gone. Not `xdotool windowclose`: it destroys the X window under the app, and GNOME's helper that
# draws X11 title bars (mutter-x11-frames) quits on the X error that follows, for the rest of the
# session; GNOME then shows no decorated X11 window at all.
settings_close() {
  local s
  for s in $(xdotool search --class "$APP_CLASS_RE" 2>/dev/null); do
    [ "$(xdotool getwindowname "$s" 2>/dev/null)" = "AiN settings" ] && xdotool windowquit "$s" 2>/dev/null
  done
  wait_for 10 '! settings_shown'
}

# ---------- other apps ----------

# copy_wayland TEXT: a native Wayland app puts TEXT on the clipboard (and keeps it a few seconds).
copy_wayland() {
  GDK_BACKEND=wayland timeout 6 "$PYTHON" -c "
import sys, gi; gi.require_version('Gtk','3.0'); from gi.repository import Gtk, Gdk, GLib
w=Gtk.Window(); w.show()
GLib.timeout_add(800, lambda: Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).set_text(sys.argv[1], -1) and False)
GLib.timeout_add(5000, Gtk.main_quit); Gtk.main()" "$1" 2>/dev/null
}
# copy_image_wayland WIDTH HEIGHT: a native Wayland app puts a picture on the clipboard, one flat
# colour (pink), and keeps it for six seconds.
copy_image_wayland() {
  GDK_BACKEND=wayland timeout 8 "$PYTHON" -c "
import sys, gi; gi.require_version('Gtk','3.0'); gi.require_version('GdkPixbuf','2.0')
from gi.repository import Gtk, Gdk, GdkPixbuf, GLib
picture = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, True, 8, int(sys.argv[1]), int(sys.argv[2])); picture.fill(0xff2d8cff)
w=Gtk.Window(); w.show()
GLib.timeout_add(800, lambda: Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).set_image(picture) and False)
GLib.timeout_add(6000, Gtk.main_quit); Gtk.main()" "$1" "$2" 2>/dev/null
}
# clipboard_image: the size of the picture the clipboard holds ("WIDTHxHEIGHT"), whichever app owns
# it; fails when it holds none. Read as an X11 client, like clipboard_text.
clipboard_image() {
  GDK_BACKEND=x11 timeout 5 "$PYTHON" -c "
import sys, gi; gi.require_version('Gtk','3.0'); from gi.repository import Gtk, Gdk
picture = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).wait_for_image()
if picture is None: sys.exit(1)
print(f'{picture.get_width()}x{picture.get_height()}')" 2>/dev/null
}
# copy_x11 TEXT: the same from an X11 client, as AiN is on GNOME (in the background for 10 s).
copy_x11() {
  GDK_BACKEND=x11 timeout 10 "$PYTHON" -c "
import sys, gi; gi.require_version('Gtk','3.0'); from gi.repository import Gtk, Gdk, GLib
GLib.timeout_add(300, lambda: Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).set_text(sys.argv[1], -1) and False)
GLib.timeout_add(9000, Gtk.main_quit); Gtk.main()" "$1" 2>/dev/null &
}
# What the clipboard holds, whichever app owns it. Read as an X11 client: GNOME lets a Wayland
# client read it only with the keyboard focus, which a background script doesn't get.
clipboard_text() {
  GDK_BACKEND=x11 timeout 5 "$PYTHON" -c "
import gi; gi.require_version('Gtk','3.0'); from gi.repository import Gtk, Gdk
print(Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).wait_for_text() or '', end='')" 2>/dev/null
}
# keys CODE...: presses then releases each Linux key code in turn (layout-independent ones only).
keys() {
  local k args=()
  for k in "$@"; do args+=("$k:1"); done
  for ((k = $# - 1; k >= 0; k--)); do args+=("${*:k+1:1}:0"); done
  ydotool key "${args[@]}" >/dev/null
}
# chord KEYCODE [MODIFIER...]: holds the modifiers, taps the key, releases the modifiers. This is
# what the desktop's shortcut portal sees, whichever keyboard layout is active.
chord() {
  local key=$1 i args=()
  shift
  for i in "$@"; do args+=("$i:1"); done
  args+=("$key:1" "$key:0")
  for ((i = $#; i >= 1; i--)); do args+=("${!i}:0"); done
  ydotool key "${args[@]}" >/dev/null
}
# shellcheck disable=SC2034  # used by the tests
# shellcheck disable=SC2034  # used by the tests
KEY_CTRL=29 KEY_ALT=56 KEY_SHIFT=42 KEY_SUPER=125 KEY_ESC=1 KEY_C=46 KEY_V=47 KEY_HOME=102 KEY_END=107
# shellcheck disable=SC2034  # used by the tests
KEY_A=30 KEY_B=48 KEY_D=32 KEY_E=18 KEY_H=35 KEY_J=36 KEY_K=37 KEY_O=24 KEY_R=19 KEY_S=31 KEY_T=20 KEY_X=45 KEY_Z=44 KEY_SPACE=57
# shellcheck disable=SC2034  # used by the tests
KEY_LEFT=105 KEY_RIGHT=106 KEY_UP=103 KEY_DOWN=108 KEY_ENTER=28 KEY_TAB=15 KEY_1=2 KEY_BACKSPACE=14
# A key code names a key by its place (where a US keyboard has that letter), while the desktop
# binds a shortcut to what the key types. The test VMs' layout is French: A and Z are where a US
# keyboard has Q and W, so Ctrl+Alt+Super+Z is pressed on the key at W's place. The other letters
# the tests use are at the same place on both.
case "$(gsettings get org.gnome.desktop.input-sources sources 2>/dev/null | sed -n "s/^[^']*'[^']*', *'\([a-z]*\).*/\1/p")" in
  fr | be)
    # shellcheck disable=SC2034  # used by the tests
    KEY_A=16 KEY_Z=17
    ;;
esac

# ---------- the app's windows ----------
# app_windows: one line per visible window of the app: id, then its title.
app_windows() {
  local w
  for w in $(app_xids); do printf '%s\t%s\n' "$w" "$(xdotool getwindowname "$w" 2>/dev/null)"; done
}
# window_count: how many visible windows the app has.
window_count() { app_windows | wc -l; }
# snapshot_windows: remembers which visible windows exist now (BEFORE_IDS).
snapshot_windows() { BEFORE_IDS=$(app_windows | cut -f1 | tr '\n' ' '); }
# wait_new_window SECONDS: waits for a visible window that wasn't in BEFORE_IDS; sets NEW_WINDOW.
wait_new_window() {
  local end=$((SECONDS + $1)) w
  while :; do
    for w in $(app_windows | cut -f1); do
      # shellcheck disable=SC2034  # the tests read it
      case " $BEFORE_IDS " in *" $w "*) ;; *) NEW_WINDOW=$w; return 0 ;; esac
    done
    [ "$SECONDS" -ge "$end" ] && return 1
    sleep 0.2
  done
}
# window_title WINDOW: its title, or empty.
window_title() { xdotool getwindowname "$1" 2>/dev/null; }
# window_width WINDOW / window_height WINDOW: its X11 size.
window_width() { xdotool getwindowgeometry --shell "$1" 2>/dev/null | sed -n 's/^WIDTH=//p'; }
window_height() { xdotool getwindowgeometry --shell "$1" 2>/dev/null | sed -n 's/^HEIGHT=//p'; }
# window_visible WINDOW: whether the app shows that window now.
window_visible() { app_xids | grep -qx "$1"; }
# wait_window_gone SECONDS WINDOW: until the app hides it.
wait_window_gone() {
  local end=$((SECONDS + $1))
  while window_visible "$2"; do
    [ "$SECONDS" -ge "$end" ] && return 1
    sleep 0.2
  done
}

# ---------- the desktop's shortcut grant ----------
# AiN binds on Wayland through the GlobalShortcuts portal, which asks the user once; GNOME Shell
# keeps that answer. The only reliable test of the grant is a real key press: shortcut_popup fires
# Super+Shift+B and says whether the popup opened. allow_shortcuts_dialog answers the one-time
# dialog (a Wayland window xdotool cannot see) by keyboard: Enter, then Tab+Enter, until the
# shortcut works. shortcuts_granted reports the portal permission store entry, when GNOME keeps one.
shortcut_popup() {
  for _ in 1 2; do
    snapshot_windows
    chord "$KEY_B" "$KEY_SUPER" "$KEY_SHIFT"
    wait_new_window 8 || continue
    SHORTCUT_WINDOW=$NEW_WINDOW
    [ "$(window_role "$NEW_WINDOW")" = popup ] && return 0
    SHORTCUT_WINDOW=
  done
  return 1
}
close_shortcut_popup() {
  [ -n "$SHORTCUT_WINDOW" ] || return 0
  keys "$KEY_ESC"
  wait_window_gone 5 "$SHORTCUT_WINDOW" || true
  SHORTCUT_WINDOW=
}
allow_shortcuts_dialog() {
  shortcut_popup && { close_shortcut_popup; return 0; }
  answer_shortcuts_dialog || return 1
  shortcut_popup && { close_shortcut_popup; return 0; }
  return 1
}
# grant_dconf: the shortcuts GNOME's provider stored for this app.
grant_dconf() {
  dconf dump /org/gnome/settings-daemon/global-shortcuts/dev.satcom.ain/ 2>/dev/null | grep -q .
}
# shortcuts_granted: whether the portal's permission store has an entry for this app (GNOME 50
# answers through the Shell instead, so this is a diagnostic, not the gate).
shortcuts_granted() {
  timeout 5 gdbus call --session --dest org.freedesktop.impl.portal.PermissionStore \
    --object-path /org/freedesktop/impl/portal/PermissionStore \
    --method org.freedesktop.impl.portal.PermissionStore.Lookup global-shortcuts dev.satcom.ain >/dev/null 2>&1
}

# allow_screenshots: answers the desktop's question about screenshots before it is asked. The
# Screenshot portal asks the user once per app and keeps the answer (a "no" too, without asking
# again); an app outside a sandbox is the one with no name there.
allow_screenshots() {
  local app
  for app in "" dev.satcom.ain; do
    timeout 5 gdbus call --session --dest org.freedesktop.impl.portal.PermissionStore       --object-path /org/freedesktop/impl/portal/PermissionStore       --method org.freedesktop.impl.portal.PermissionStore.SetPermission screenshot true screenshot "$app" "['yes']" >/dev/null 2>&1
  done
}

# ---------- zones ----------
# Zones act on the window the user is in, which on GNOME's Wayland only GNOME Shell can name and
# move: AiN's extension does (the runner installs it, as Settings → Zones would), over D-Bus.
# zones_skipped: zones need AiN's GNOME Shell extension, which the runner never installs on a direct
# VM (its extensions are its user's own, VMTEST_DIRECT=1): there the zones checks are skipped, not failed.
zones_skipped() { [ -n "${VMTEST_DIRECT:-}" ] && ! zones_helper; }
# zones_helper: whether the extension answers.
zones_helper() {
  timeout 3 gdbus call --session --dest dev.satcom.AiN.Zones --object-path /dev/satcom/AiN/Zones \
    --method dev.satcom.AiN.Zones.Version 2>/dev/null | grep -q "[0-9]"
}
# The frame of the window that has the focus, as GNOME Shell has it: "X Y WIDTH HEIGHT".
focused_frame() {
  local id
  id=$(timeout 3 gdbus call --session --dest dev.satcom.AiN.Zones --object-path /dev/satcom/AiN/Zones \
    --method dev.satcom.AiN.Zones.Focused 0 2>/dev/null | sed -n 's/.*uint64 \([0-9]*\).*/\1/p')
  [ -n "$id" ] && [ "$id" != 0 ] || return 1
  timeout 3 gdbus call --session --dest dev.satcom.AiN.Zones --object-path /dev/satcom/AiN/Zones \
    --method dev.satcom.AiN.Zones.Frame "$id" 2>/dev/null | sed -n 's/^(true, \(-\{0,1\}[0-9]*\), \(-\{0,1\}[0-9]*\), \([0-9]*\), \([0-9]*\))$/\1 \2 \3 \4/p'
}
# pointer_down / pointer_up: the left button held, for a drag (the absolute pointer only).
pointer_down() {
  pointer_ready || return 1
  printf 'down\n' | timeout 1 tee "$POINTER_FIFO" >/dev/null 2>&1 || true
}
pointer_up() {
  pointer_ready || return 1
  printf 'up\n' | timeout 1 tee "$POINTER_FIFO" >/dev/null 2>&1 || true
}

editor_open() {
  systemctl --user stop vmtest-editor 2>/dev/null
  systemctl --user reset-failed vmtest-editor 2>/dev/null
  if flatpak info org.gnome.TextEditor >/dev/null 2>&1; then
    flatpak kill org.gnome.TextEditor 2>/dev/null
    rm -rf ~/.var/app/org.gnome.TextEditor/data
    systemd-run --user --unit=vmtest-editor --collect flatpak run org.gnome.TextEditor >/dev/null 2>&1
  else
    # The distribution's own build (the dev VM has it; the templates use the flatpak).
    rm -rf ~/.config/gnome-text-editor ~/.local/share/gnome-text-editor ~/.cache/gnome-text-editor \
      ~/.config/org.gnome.TextEditor ~/.local/share/org.gnome.TextEditor ~/.cache/org.gnome.TextEditor
    systemd-run --user --unit=vmtest-editor --collect gnome-text-editor >/dev/null 2>&1
  fi
  # A Wayland window, out of xdotool's sight: its process (comm, cut to 15 characters), then time to draw.
  wait_for 40 'pgrep -x gnome-text-edit >/dev/null' && sleep 4
}
editor_close() {
  systemctl --user stop vmtest-editor 2>/dev/null
  flatpak kill org.gnome.TextEditor 2>/dev/null
  rm -rf ~/.var/app/org.gnome.TextEditor/data ~/.config/gnome-text-editor ~/.local/share/gnome-text-editor \
    ~/.cache/gnome-text-editor ~/.config/org.gnome.TextEditor ~/.local/share/org.gnome.TextEditor ~/.cache/org.gnome.TextEditor
}
