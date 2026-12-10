# shellcheck shell=bash disable=SC2016  # check/wait_for evaluate their single-quoted conditions later
# The app starts from its default settings, and the island settles at the top of the screen.
start_app
log=$(app_log)
check T01 "app running" 'app_running' "service not active"
check T02 "no error at start" '! grep -qiE "panicked|couldn.t open|could not shape|no folder for" <<<"$log"' \
  "$(grep -iE "panicked|couldn.t|could not|no folder" <<<"$log" | head -2 | tr '\n' ' ')"
w=$(island)
check T03 "the island is an X11 (XWayland) window" '[ -n "$w" ]' "no X11 window of class $APP_CLASS and the island's size: $(app_windows | tr '\n\t' '; ')"
[ -n "$w" ] || return 0
fold_island
wgeom "$w"
check T04W "its window is the fixed canvas, centered at the top" \
  '[ "$WW" -ge "$ISLAND_W" ] && [ "$WH" = "$ISLAND_H" ] && [ $((WX + WW / 2 - SW / 2)) -ge -1 ] && [ $((WX + WW / 2 - SW / 2)) -le 1 ]' "${WW}x$WH at $WX,$WY"
pill "$w"
check T04 "the pill is centered" '[ $((X + WIDTH / 2 - SW / 2)) -ge -2 ] && [ $((X + WIDTH / 2 - SW / 2)) -le 2 ]' "x=$X w=$WIDTH"
check T05 "at the top of the screen" '[ "$Y" -ge 0 ] && [ "$Y" -le 40 ]' "y=$Y"
# An unmanaged window: GNOME keeps those above every other window, on every workspace, and out of
# its window lists (97-window-rules looks at each).
check T06 "kept above, on all workspaces: GNOME doesn't manage the window" 'unmanaged "$w"' "the window is managed: $(xprop -id "$w" _NET_WM_STATE)"
check T07 "folded, it's pill-sized" '[ "$HEIGHT" -lt 100 ] && [ "$WIDTH" -le 500 ]' "${WIDTH}x$HEIGHT"
check T07B "one window at start: the island" '[ "$(window_count)" = 1 ]' "$(app_windows | tr '\n\t' '; ')"
shot launch
look T07C "the pill shows its glances (the clock at the left), black, flush with the screen's top" launch
