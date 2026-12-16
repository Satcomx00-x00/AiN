# shellcheck shell=bash disable=SC2016,SC2034  # conditions are evaluated later by check/wait_for; lib.sh reads APP_ENV and SETTINGS_EXTRA
# timeout: 900
# The global shortcuts, as a user presses them: ydotool sends the real keys to the compositor, so
# this exercises the whole chain — GNOME's GlobalShortcuts portal, AiN's registration, and the
# window or action each command opens. The defaults are the ones listed in the README.

start_app
# Let the app ask the portal to bind before the first key press.
sleep 3
# The portal asks once per user; the answer is remembered by GNOME Shell.
shot shortcuts-portal
allowed=0
# shellcheck disable=SC2034  # read by the check below, through eval
allow_shortcuts_dialog && allowed=1
check X01 "a real key press opens the first shortcut's popup" '[ "$allowed" = 1 ]' "Super+Shift+B opened nothing"
check X02 "AiN logs no shortcut registration failure" '! grep -qi "ain: shortcut for " <<<"$(app_log)"' \
  "$(grep -i "ain: shortcut for " <<<"$(app_log)" | tail -2 | tr '\n' ' ')"
check X03 "the island is folded before the shortcuts are pressed" 'is_folded "$(island)"' "$(pill "$(island)" 2>/dev/null; echo "${WIDTH}x$HEIGHT")"
base_windows=$(window_count)

# popup_shortcut ID WHAT SHOT KEYCODE MODIFIER...: the chord opens the popup (the launcher-sized
# window, a little above the screen's middle); Escape closes it.
popup_shortcut() {
  local id=$1 what=$2 name=$3 key=$4 w=
  shift 4
  for _ in 1 2; do
    snapshot_windows
    NEW_WINDOW=
    chord "$key" "$@"
    if wait_new_window 8; then w=$NEW_WINDOW; break; fi
  done
  if [ -z "$w" ]; then
    check "$id" "$what" 'false' "no visible popup after the shortcut"
    return 1
  fi
  wgeom "$w"
  check "$id" "$what" '[ "$(window_role "$w")" = popup ]' "a window ${WW}x$WH at $WX,$WY ($(window_role "$w"))"
  check "$id-place" "it sits centered, above the screen's middle" \
    '[ $((WX + WW / 2 - SW / 2)) -ge -2 ] && [ $((WX + WW / 2 - SW / 2)) -le 2 ] && [ "$WY" -gt 0 ] && [ "$WY" -lt $((SH / 2)) ]' "${WW}x$WH at $WX,$WY on ${SW}x$SH"
  sleep 1
  shot "$name"
  keys "$KEY_ESC"
  wait_window_gone 5 "$w" || true
  check "$id-esc" "Esc closes it" '! window_visible "$w"' "still visible"
  return 0
}

popup_shortcut X10 "Super+Shift+B opens the clipboard history" shortcut-clipboard "$KEY_B" "$KEY_SUPER" "$KEY_SHIFT"
look X10-shown "the clipboard history's popup: a search field over the list of what was copied" shortcut-clipboard
popup_shortcut X11 "Super+Alt+Space opens the command palette" shortcut-palette "$KEY_SPACE" "$KEY_SUPER" "$KEY_ALT"
look X11-shown "the command palette: a search field over apps and commands" shortcut-palette
popup_shortcut X16 "Ctrl+Alt+K opens the cockpit's question" shortcut-cockpit "$KEY_K" "$KEY_CTRL" "$KEY_ALT"
look X16-shown "the cockpit's popup, or why it can't ask (no agent set up)" shortcut-cockpit

# Zones act on the window the user is in, which only GNOME Shell can name: AiN's extension does,
# installed by the runner as Settings → Zones would. The picker covers the screen's work area.
if zones_skipped; then
  skip X12 "the zones picker and moving a window, through AiN's GNOME Shell extension" "a direct VM never gets the extension, its extensions are its user's own: run a cloned target (--targets f44) for zones"
else
  check X12H "AiN's GNOME Shell extension for zones is running" 'zones_helper' \
    "enabled: $(gsettings get org.gnome.shell enabled-extensions); $(gnome-extensions info ain-zones@satcom.dev 2>&1 | grep -iE "state|error" | tr '\n' ' ')"
  editor_open
  before=$(focused_frame)
  check X12F "a window has the focus for zones to move" '[ -n "$before" ]' "the extension names no focused window"
  z=
  for _ in 1 2; do
    snapshot_windows
    NEW_WINDOW=
    chord "$KEY_Z" "$KEY_CTRL" "$KEY_ALT" "$KEY_SUPER"
    if wait_new_window 8; then z=$NEW_WINDOW; break; fi
  done
  if [ -n "$z" ]; then
    wgeom "$z"
    check X12 "Ctrl+Alt+Super+Z opens the zones picker" '[ "$(window_role "$z")" = cover ]' "a window ${WW}x$WH at $WX,$WY ($(window_role "$z"))"
    check X13 "the zones picker covers the screen's work area" '[ "$WW" -ge $((SW - 2)) ] && [ "$WH" -ge $((SH - 80)) ]' "${WW}x$WH on ${SW}x${SH}"
    sleep 1
    shot zones-picker
    look X13-shown "the zones picker: numbered zones over the dimmed screen, and how to pick one" zones-picker
    keys "$KEY_ESC"
    wait_window_gone 8 "$z" || true
    check X14 "Esc closes the zones picker" '! window_visible "$z"' "still visible"
    check X14B "and leaves the window where it was" '[ "$(focused_frame)" = "$before" ]' "before: $before, now: $(focused_frame)"

    # Again, picking the first zone: the window in focus moves there.
    snapshot_windows
    NEW_WINDOW=
    chord "$KEY_Z" "$KEY_CTRL" "$KEY_ALT" "$KEY_SUPER"
    if wait_new_window 8; then
      z=$NEW_WINDOW
      sleep 0.6
      keys "$KEY_1"
      wait_window_gone 8 "$z" || true
      sleep 1
      after=$(focused_frame)
      check X14C "picking zone 1 closes the picker" '! window_visible "$z"' "still visible"
      check X14D "and moves the window into the zone" '[ -n "$after" ] && [ "$after" != "$before" ]' "before: $before, now: ${after:-no focused window}"
      shot zones-snapped
      look X14E "the text editor fills a zone of the screen (the first of the layout)" zones-snapped
      chord "$KEY_RIGHT" "$KEY_CTRL" "$KEY_ALT" "$KEY_SUPER"
      sleep 1.5
      next=$(focused_frame)
      check X14F "Ctrl+Alt+Super+Right moves it to the next zone" '[ -n "$next" ] && [ "$next" != "$after" ]' "zone 1: $after, now: ${next:-no focused window}"
    else
      check X14C "picking zone 1 closes the picker" 'false' "the picker didn't open a second time"
    fi
  else
    check X12 "Ctrl+Alt+Super+Z opens the zones picker" 'false' "no zone window after the shortcut: $(app_log | grep -i zone | tail -2 | tr '\n' ' ')"
  fi
  editor_close
fi

# The action shortcuts open no window: each one must reach the app without killing it.
for entry in "X20:Ctrl+Alt+D:dictation:$KEY_D" "X21:Ctrl+Alt+R:read aloud:$KEY_R" \
             "X22:Ctrl+Alt+O:spelling:$KEY_O" "X23:Ctrl+Alt+H:transcript:$KEY_H"; do
  IFS=: read -r id name what key <<<"$entry"
  chord "$key" "$KEY_CTRL" "$KEY_ALT"
  sleep 1.5
  check "$id" "$name ($what) reaches the app without a crash" 'app_alive' "$(app_log | tail -3 | tr '\n' ' ')"
done
# Dictation and the transcript started on their key (or said why they can't): the same key stops them.
chord "$KEY_D" "$KEY_CTRL" "$KEY_ALT"; sleep 1
chord "$KEY_H" "$KEY_CTRL" "$KEY_ALT"; sleep 1
shot shortcuts-actions

check X30 "all shortcuts left the window count unchanged" 'wait_for 8 "[ \"\$(window_count)\" -le $base_windows ]"' "before=$base_windows now=$(window_count): $(app_windows | tr '\n\t' '; ')"
check X31 "no panic after the shortcuts" '! grep -qiE "panicked at|segmentation fault|core dumped" <<<"$(app_log)"' \
  "$(grep -iE "panicked at|segmentation fault|core dumped" <<<"$(app_log)" | head -2 | tr '\n' ' ')"

# The grant outlives the app: a restart keeps the shortcuts usable without a new dialog.
#
# The same restart asks for a capture, through the development hook rather than its shortcut:
# the default, Alt+Super+S, is GNOME's own (it turns the screen reader on and off), and GNOME acts
# on its own shortcuts before any app's, so pressing it there only starts the screen reader. The
# capture takes the screen through the desktop (on Wayland no app sees it by itself), which asks
# the user once and keeps the answer: the test gives it. The editor then opens over the screen.
metric X15 gnome_own_alt_super_s "$(gsettings get org.gnome.settings-daemon.plugins.media-keys screenreader 2>/dev/null | tr -d ' ')"
allow_screenshots
cover_window() {
  local c
  for c in $(app_xids); do
    [ "$(window_role "$c")" = cover ] && { echo "$c"; return 0; }
  done
  return 1
}
APP_ENV=(AIN_TRY_COMMAND=screenshot.capture)
restart_app
APP_ENV=()
wait_for 20 'cover_window >/dev/null'
c=$(cover_window)
check X15 "the capture command opens its editor" '[ -n "$c" ]' \
  "the app's windows: $(for w in $(app_xids); do echo -n "$(window_role "$w") "; done)$(app_log | grep -iE "capture|screenshot" | tail -2 | tr '\n' ' ')"
if [ -n "$c" ]; then
  wgeom "$c"
  check X15A "the editor covers the screen exactly" '[ "$WX" = 0 ] && [ "$WY" = 0 ] && [ "$WW" = "$SW" ] && [ "$WH" = "$SH" ]' "${WW}x$WH at $WX,$WY on ${SW}x$SH"
  sleep 1
  shot capture
  look X15-shown "the capture editor: the screen as it was, dimmed, and how to pick an area" capture
  keys "$KEY_ESC"; sleep 0.4; keys "$KEY_ESC"
  wait_window_gone 8 "$c" || true
  check X15B "Esc closes the capture editor" '! window_visible "$c"' "still visible"
fi
popup_shortcut X32 "a shortcut still works after a restart" shortcut-restart "$KEY_B" "$KEY_SUPER" "$KEY_SHIFT"

fold_island
shot shortcuts
