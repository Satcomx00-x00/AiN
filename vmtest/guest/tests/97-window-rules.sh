# shellcheck shell=bash disable=SC2016  # check/wait_for evaluate their single-quoted conditions later
# timeout: 300
# How AiN's windows stand with GNOME: the island is an unmanaged X11 window (GNOME has no
# layer-shell, so the app goes through XWayland there), which GNOME keeps above its own windows,
# on every workspace and out of the task switcher; the settings window is an ordinary one; and
# only the island's input follows the pill (its window stays one size, shaped instead of resized).

start_app
w=$(island)
fold_island
check W01 "the island is kept above other windows: GNOME doesn't manage it" 'unmanaged "$w"' "$(xprop -id "$w" _NET_WM_STATE)"
check W02 "the island is the app's, by its X11 class" 'xprop -id "$w" WM_CLASS | grep -q "\"$APP_CLASS\""' "$(xprop -id "$w" WM_CLASS)"
clients=$(xprop -root _NET_CLIENT_LIST)
check W03 "the island stays out of the task switcher" '! grep -qiE "0x0*$(printf %x "$w")([, ]|$)" <<<"$clients"' "$clients"
type=$(xprop -id "$w" _NET_WM_WINDOW_TYPE)
check W04 "the island doesn't claim to be an ordinary window" '! grep -q "_NET_WM_WINDOW_TYPE_NORMAL" <<<"$type"' "$type"
pill "$w"
wgeom "$w"
window=$WW
check W05 "folded, the input area is smaller than the window" '[ "$WIDTH" -lt "$WW" ] && [ "$HEIGHT" -lt "$WH" ]' "input=${WIDTH}x$HEIGHT window=${WW}x$WH"
check W05B "folded, the input is one rectangle: the pill" '[ "$(shape_rects "$w" | wc -l)" = 1 ]' "$(shape_rects "$w" | tr '\n' ';')"

open_island_sure
pill "$w"
check W06 "open, the input area covers the panel" '[ "$HEIGHT" -gt 100 ] && [ "$WIDTH" -gt 300 ]' "${WIDTH}x$HEIGHT"
check W07 "open, the island is centered" '[ $((X + WIDTH / 2 - SW / 2)) -ge -2 ] && [ $((X + WIDTH / 2 - SW / 2)) -le 2 ]' "x=$X w=$WIDTH"
wgeom "$w"
check W08 "open, the window is the size it was" '[ "$WW" = "$window" ] && [ "$WH" = "$ISLAND_H" ]' "${WW}x$WH, was ${window} wide"
fold_island

# Settings: an ordinary window, shown when asked, closed without destroying it under GNOME.
gear
wait_for 15 settings_shown || { gear; wait_for 10 settings_shown; }
s=$(settings_window)
check W10 "the settings window is visible" '[ -n "$s" ]' "window state: $(settings_state)"
if [ -n "$s" ]; then
  sstate=$(xprop -id "$s" _NET_WM_STATE)
  check W11 "Settings is not always-on-top" '! grep -q ABOVE <<<"$sstate"' "$sstate"
  check W12 "Settings has its own title" '[ "$(xdotool getwindowname "$s")" = "AiN settings" ]' "$(xdotool getwindowname "$s")"
  check W12B "GNOME manages Settings: a window like any other" '! unmanaged "$s" && xprop -id "$s" WM_STATE | grep -q Normal' "$(xprop -id "$s" WM_STATE | tr '\n' ' ')"
  # Under the island: the island must still show, above Settings, and still open over it.
  fold_island
  xdotool windowmove "$s" $((SW / 2 - 410)) 0
  sleep 1
  open_island_sure
  shot window-rules-above
  look W12C "the open island is drawn over the settings window, which is under it at the top of the screen" window-rules-above
  check W12D "the island opens over Settings" 'is_open "$w"' "$(pill "$w"; echo "${WIDTH}x$HEIGHT")"
  fold_island
fi
settings_close
check W13 "Settings closes cleanly" '! settings_shown' "window state: $(settings_state)"
check W14 "no window was left behind" '[ "$(window_count)" -le 1 ]' "visible app windows: $(window_count)"
shot window-rules
