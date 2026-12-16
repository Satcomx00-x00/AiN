# shellcheck shell=bash disable=SC2016  # check evaluates its single-quoted conditions later
# timeout: 300
# Several monitors. On GNOME the app runs through XWayland, where GPUI's one display is the whole X
# screen: a window sized to it covers every monitor. The overview must cover the monitor it belongs
# to (the primary one, or the one picked in Settings) and the island must be on that monitor too.
#
# The desktop under test has one screen, so this builds its own: a throw-away GNOME Shell with
# virtual monitors (monitors.sh), apart from the user's session. It needs `dbus-run-session`
# (`dnf install dbus-daemon`).

MONITORS_SH=~/vmtest/guest/monitors.sh
[ -x "$MONITORS_SH" ] || MONITORS_SH="$(dirname "${BASH_SOURCE[0]}")/../monitors.sh"

# monitors NAME MONITORS [SETTINGS [OPTION...]]: runs monitors.sh (its options after the settings) and
# keeps its answer in $OUT.
monitors() {
  local envs=() e
  for e in "${OFFLINE_ENV[@]}"; do envs+=(--env "$e"); done
  OUT=$("$MONITORS_SH" --bin "$BIN" --monitors "$2" --settings "${3:-}" "${envs[@]}" "${@:4}" 2>&1)
}
# monitor INDEX: sets MX MY MW MH to that monitor's rectangle.
monitor() { read -r MX MY MW MH < <(awk -v i="$1" '$1 == "MONITOR" && $2 == i { print $3, $4, $5, $6 }' <<<"$OUT"); }
# overview: the app's biggest window is the overview; sets OX OY OW OH and OM (its monitor), and
# island sets IM, the monitor of the island: the window 840+ wide and 404 high.
overview() { read -r OX OY OW OH OM < <(awk -v c="$APP_CLASS" '$1 == "WINDOW" && $2 == c && $5 * $6 > best { best = $5 * $6; v = $3 " " $4 " " $5 " " $6 " " $7 } END { print v }' <<<"$OUT"); }
island_monitor() { IM=$(awk -v c="$APP_CLASS" '$1 == "WINDOW" && $2 == c && $6 == 404 { print $7; exit }' <<<"$OUT"); }
runs() { ! grep -q '^ERROR' <<<"$OUT"; }
why() { grep '^ERROR\|^LOG' <<<"$OUT" | tr '\n' ' '; }
rect() { echo "${OW}x$OH at $OX,$OY on monitor ${OM:-?}"; }

# Two monitors side by side, the first one the primary: the overview is that monitor, not both.
monitors two "1600x900,1280x720"
check M00 "the test desktop with two virtual monitors starts" runs "$(why)"
if runs; then
  monitor 0; m0="$MX $MY $MW $MH"
  monitor 1; m1="$MX $MY $MW $MH"
  overview
  island_monitor
  check M01 "two monitors: the overview is exactly the primary monitor" '[ "$OX $OY $OW $OH" = "$m0" ]' "$(rect), the monitor is $m0"
  check M02 "two monitors: the overview is not stretched over both" '[ "$OW" -lt 2880 ]' "$(rect)"
  check M03 "two monitors: the island is on the primary monitor too" '[ "$IM" = 0 ]' "island on monitor ${IM:-none}"

  # The second one picked in Settings: the overview is that one, smaller, and elsewhere on the desktop.
  monitors second "1600x900,1280x720" '{"general":{"screen":"Meta-1"}}'
  if runs; then
    overview
    island_monitor
    check M04 "second monitor picked: the overview is exactly that monitor" '[ "$OX $OY $OW $OH" = "$m1" ]' "$(rect), the monitor is $m1 (is it named Meta-1?)"
    check M05 "second monitor picked: the island follows" '[ "$IM" = 1 ]' "island on monitor ${IM:-none}"
  else
    check M04 "second monitor picked: the overview is exactly that monitor" false "$(why)"
  fi
fi

# A toast sits in the top right corner of the screen the pill is on, not of the whole desktop. It
# is the only 324-wide window (TOASTS_W); the sample lasts fifteen seconds from about the third.
toast() { read -r TX TY TW TH TM < <(awk -v c="$APP_CLASS" -v w="$TOASTS_W" '$1 == "WINDOW" && $2 == c && $5 == w { print $3, $4, $5, $6, $7; exit }' <<<"$OUT"); }
toasts() {
  monitors "$1" "1600x900,1280x720" "$2" --env AIN_TRY_NOTIFICATION=1 --command "" --wait 8
}
toasts toast-primary '{"notifications":{"format":"toast","seconds":15}}'
if runs; then
  monitor 0; toast
  check M07 "two monitors: a toast is in the top right corner of the primary monitor" \
    '[ -n "$TX" ] && [ "$TM" = 0 ] && [ $((TX + TW)) -le $((MX + MW)) ] && [ $((TX + TW)) -ge $((MX + MW - 40)) ] && [ "$TY" -le $((MY + 60)) ]' \
    "toast ${TW:-none}x${TH:-} at ${TX:-},${TY:-} on monitor ${TM:-?}, the monitor is $MX $MY $MW $MH"
else
  check M07 "two monitors: a toast is in the top right corner of the primary monitor" false "$(why)"
fi
toasts toast-second '{"general":{"screen":"Meta-1"},"notifications":{"format":"toast","seconds":15}}'
if runs; then
  monitor 1; toast
  check M08 "second monitor picked: the toast is in the top right corner of that monitor" \
    '[ -n "$TX" ] && [ "$TM" = 1 ] && [ $((TX + TW)) -le $((MX + MW)) ] && [ $((TX + TW)) -ge $((MX + MW - 40)) ] && [ "$TY" -le $((MY + 60)) ]' \
    "toast ${TW:-none}x${TH:-} at ${TX:-},${TY:-} on monitor ${TM:-?}, the monitor is $MX $MY $MW $MH"
else
  check M08 "second monitor picked: the toast is in the top right corner of that monitor" false "$(why)"
fi

# One monitor: nothing to cut, the overview is the screen as before.
monitors one "1600x900"
if runs; then
  monitor 0; overview
  check M06 "one monitor: the overview is the whole screen" '[ "$OX $OY $OW $OH" = "$MX $MY $MW $MH" ]' "$(rect), the monitor is $MX $MY $MW $MH"
else
  check M06 "one monitor: the overview is the whole screen" false "$(why)"
fi
