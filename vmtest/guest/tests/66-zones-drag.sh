# shellcheck shell=bash disable=SC2016,SC2034  # conditions are evaluated later by check/wait_for, with the variables set here
# timeout: 400
# Zones by dragging: a window dragged with Shift held shows the zones over the screen, which let
# every click through (the drag goes on under them), and dropped on a zone, the window fills it.
# On GNOME's Wayland that is AiN's GNOME Shell extension at work: it says a window is being moved,
# where the pointer is, and moves the window at the drop.
ensure_app
if zones_skipped; then
  skip Z01 "zones by dragging, through AiN's GNOME Shell extension" "a direct VM never gets the extension, its extensions are its user's own: run a cloned target (--targets f44) for zones"
  return 0
fi
check Z01 "AiN's GNOME Shell extension for zones is running" 'zones_helper' \
  "enabled: $(gsettings get org.gnome.shell enabled-extensions); $(gnome-extensions info ain-zones@satcom.dev 2>&1 | grep -iE "state|error" | tr '\n' ' ')"
if ! pointer_ready; then
  check Z02 "the absolute pointer is there to drag with" 'false' "guest/ain-pointer.c didn't build or start"
  return 0
fi
editor_open
before=$(focused_frame)
check Z02 "a window has the focus for zones to move" '[ -n "$before" ]' "the extension names no focused window"
[ -n "$before" ] || { editor_close; return 0; }
read -r fx fy fw _ <<<"$before"
base_windows=$(window_count)

# Its title bar, left of the middle (the title itself): press, start the move, then Shift.
tx=$((fx + fw / 2 - 120)) ty=$((fy + 22))
point "$tx" "$ty"
sleep 0.4
pointer_down
sleep 0.3
for i in 1 2 3 4 5 6; do
  pointer_move $((tx - i * 8)) $((ty + i * 6))
  sleep 0.05
done
ydotool key "$KEY_SHIFT:1" >/dev/null
# To the left of the screen, mid height: the first zone of the default layout.
dx=$((SW / 8)) dy=$((SH / 2))
for i in $(seq 1 20); do
  pointer_move $((tx - 48 + (dx - tx + 48) * i / 20)) $((ty + 36 + (dy - ty - 36) * i / 20))
  sleep 0.04
done
sleep 1
o=
for w in $(app_xids); do [ "$(window_role "$w")" = cover ] && o=$w; done
check Z03 "dragging with Shift shows the zones over the screen" '[ -n "$o" ]' "the app's windows: $(for w in $(app_xids); do echo -n "$(window_role "$w") "; done)$(app_log | grep -i zone | tail -2 | tr '\n' ' ')"
if [ -n "$o" ]; then
  check Z04 "the overlay takes no click: the drag goes on under it" '[ -z "$(shape_rects "$o")" ]' "its input: $(shape_rects "$o" | tr '\n' ';')"
  check Z05 "GNOME doesn't manage the overlay" 'unmanaged "$o"' "$(xprop -id "$o" _NET_WM_STATE)"
fi
shot zones-drag
look Z06 "the zones outlined over the screen, the one under the pointer (the left one) lit, the text editor dragged over it" zones-drag
pointer_up
sleep 0.2
ydotool key "$KEY_SHIFT:0" >/dev/null
sleep 1.5
after=$(focused_frame)
check Z07 "dropped on a zone, the window moves into it" '[ -n "$after" ] && [ "$after" != "$before" ]' "before: $before, now: ${after:-no focused window}"
read -r ax _ aw _ <<<"${after:-0 0 0 0}"
check Z08 "it fills the zone under the pointer: at the screen's left, narrower than half of it" \
  '[ "$ax" -ge 0 ] && [ "$ax" -le $((SW / 8)) ] && [ "$aw" -gt 100 ] && [ "$aw" -lt $((SW / 2)) ]' "frame: ${after:-none} on ${SW}x$SH"
check Z09 "the overlay goes at the drop" 'wait_for 8 "[ \"\$(window_count)\" -le $base_windows ]"' "the app's windows: $(for w in $(app_xids); do echo -n "$(window_role "$w") "; done)"
shot zones-dropped
look Z10 "the text editor fills the left zone of the screen" zones-dropped
check Z11 "the app lived through the drag" 'app_alive' "$(app_log | tail -3 | tr '\n' ' ')"
editor_close
