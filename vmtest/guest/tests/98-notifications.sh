# shellcheck shell=bash disable=SC2016,SC2034  # conditions are evaluated later by check/wait_for; lib.sh reads APP_ENV and SETTINGS_EXTRA
# timeout: 600
# A notification in each of the three ways Settings → Notifications offers: in the pill, as a
# bubble under it, as a toast in a corner of the screen. The sample is the one of the Test button
# there, asked for at start (AIN_TRY_NOTIFICATION). Each must show, take the pointer only where it
# is drawn, and leave by itself when its time is up.

# first_toasts: the app's toast window, when it shows one.
toasts_window() {
  local t
  for t in $(app_xids); do
    [ "$(window_role "$t")" = toasts ] && { echo "$t"; return 0; }
  done
  return 1
}
# notified FORMAT: starts the app from the test settings with notifications shown that way, for
# eight seconds each, and the sample asked for.
notified() {
  SETTINGS_EXTRA="{\"notifications\":{\"format\":\"$1\",\"seconds\":8}}"
  APP_ENV=(AIN_TRY_NOTIFICATION=1)
  start_app
  APP_ENV=()
  SETTINGS_EXTRA=
}

# In the pill: it widens to say it, in place of its glances, and stays one rectangle.
notified pill
w=$(island)
pill "$w"
base=$WIDTH
check N01 "the island starts" '[ -n "$w" ]' "$(app_log | tail -3 | tr '\n' ' ')"
check N02 "the pill widens for the notification" 'wait_for 12 "pill $w && [ \$WIDTH -gt $((base + 40)) ]"' "$(pill "$w"; echo "pill ${WIDTH}x$HEIGHT, was ${base} wide")"
shot notification-pill
look N03 "the pill shows the test notification: a bell, \"This is a test notification\" and the start of its text" notification-pill
check N04 "it stays folded, one rectangle" 'is_folded "$w" && [ "$(shape_rects "$w" | wc -l)" = 1 ]' "$(shape_rects "$w" | tr '\n' ';')"
check N05 "the pill is itself again once the notification's time is up" 'wait_for 20 "pill $w && [ \$WIDTH -le $base ]"' "$(pill "$w"; echo "pill ${WIDTH}x$HEIGHT, was ${base} wide")"
check N06 "no extra window for a notification in the pill" '[ "$(window_count)" = 1 ]' "$(app_windows | tr '\n\t' '; ')"

# A bubble: a card under the pill, in the island's own window, which takes the pointer there too.
notified bubble
w=$(island)
check N10 "a bubble adds its area to the island's input, under the pill" 'wait_for 12 "geom $w && [ \$HEIGHT -gt 70 ]"' "$(shape_rects "$w" | tr '\n' ';')"
shot notification-bubble
look N11 "a card under the pill: the test notification, its text, \"Got it\" and a close column" notification-bubble
geom "$w"
check N12 "the bubble is centered under the pill" '[ $((X + WIDTH / 2 - SW / 2)) -ge -2 ] && [ $((X + WIDTH / 2 - SW / 2)) -le 2 ]' "input ${WIDTH}x$HEIGHT at $X,$Y"
check N13 "the pill stays folded beside it" 'is_folded "$w"' "$(pill "$w"; echo "${WIDTH}x$HEIGHT")"
check N14 "no extra window for a bubble" '[ "$(window_count)" = 1 ]' "$(app_windows | tr '\n\t' '; ')"
# The pointer on the bubble holds it there: its time waits.
bx=$((X + WIDTH / 2)) by=$((Y + HEIGHT - 30))
point "$bx" "$by"
sleep 10
check N15 "the bubble stays while the pointer is on it" 'geom "$w" && [ "$HEIGHT" -gt 70 ]' "$(shape_rects "$w" | tr '\n' ';')"
shot notification-bubble-held
point "$bx" $((by + 300))
check N16 "and leaves once its time is up, the input back to the pill" 'wait_for 20 "[ \"\$(shape_rects $w | wc -l)\" = 1 ] && is_folded $w"' "$(shape_rects "$w" | tr '\n' ';')"

# A toast: its own window, in the corner the settings name (top right by default), which never
# takes the focus and only takes the pointer on its cards.
notified toast
w=$(island)
check N20 "a toast opens its own window" 'wait_for 12 "toasts_window >/dev/null"' "$(app_windows | tr '\n\t' '; ') $(app_log | tail -3 | tr '\n' ' ')"
t=$(toasts_window)
shot notification-toast
look N21 "a card in the top right corner of the screen: the test notification, its text, \"Got it\"" notification-toast
if [ -n "$t" ]; then
  wgeom "$t"
  check N22 "in the top right corner of the screen" '[ $((WX + WW)) -le "$SW" ] && [ $((WX + WW)) -ge $((SW - 30)) ] && [ "$WY" -ge 0 ] && [ "$WY" -le 60 ]' "${WW}x$WH at $WX,$WY on ${SW}x$SH"
  check N23 "GNOME doesn't manage it: above other windows, never focused" 'unmanaged "$t"' "$(xprop -id "$t" _NET_WM_STATE)"
  geom "$t"
  check N24 "it takes the pointer on its card only" '[ "$WIDTH" -gt 0 ] && [ "$HEIGHT" -gt 0 ] && [ "$HEIGHT" -lt "$WH" ]' "input ${WIDTH}x$HEIGHT in a window ${WW}x$WH"
  check N25 "the island is still its own window, folded" 'is_folded "$w"' "$(pill "$w"; echo "${WIDTH}x$HEIGHT")"
  check N26 "the toast's window goes when its time is up" 'wait_for 25 "! toasts_window >/dev/null"' "$(app_windows | tr '\n\t' '; ')"
fi
check N30 "the app lived through all three" 'app_alive' "$(app_log | tail -3 | tr '\n' ' ')"
check N31 "no panic" '! grep -qiE "panicked at|segmentation fault|core dumped" <<<"$(app_log)"' \
  "$(grep -iE "panicked at|segmentation fault|core dumped" <<<"$(app_log)" | head -2 | tr '\n' ' ')"

# The history keeps them: the Notifications tab (behind More, in the test layout) lists the sample.
APP_ENV=(AIN_TRY_NOTIFICATION=1 AIN_TRY_TAB=notifications)
start_app
APP_ENV=()
sleep 5
shot notification-history
look N32 "the open island shows the Notifications tab, listing the test notification" notification-history
# Leave the next test an island that folds.
stop_app
