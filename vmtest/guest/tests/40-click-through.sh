# shellcheck shell=bash disable=SC2016,SC2034  # conditions are evaluated later by check/wait_for; lib.sh reads APP_ENV and SETTINGS_EXTRA
# The island's window is far bigger than the pill (it never resizes: the island unfolds inside
# it), and see-through. Only the pill takes the pointer: a click anywhere else in the window goes
# to what is under it. A window of our own under the island says which presses reached it.
ensure_app
w=$(island)
fold_island
wgeom "$w"
presses=$(mktemp)
GDK_BACKEND=x11 "$PYTHON" ~/vmtest/guest/target.py "$presses" "$WX" "$WY" "$WW" "$WH" 40 2>/dev/null &
target=$!
wait_for 15 'grep -q ready "$presses"'
t=$(xdotool search --onlyvisible --name "^vmtest target$" 2>/dev/null | head -1)
check T12A "a window sits under the island's" '[ -n "$t" ]' "the target window didn't open"
count() { grep -c "^press" "$presses"; }

pill "$w"
px=$((X + WIDTH / 2)) below=$((Y + HEIGHT + 40))
point "$px" "$below"
sleep 0.5
click
sleep 1
check T12 "a click below the pill goes through" '[ "$(count)" = 1 ]' "presses under the island: $(count)"
check T12B "and leaves the island folded" 'is_folded "$w"' "the island opened"

# Beside the pill, at its height: still the island's window, still not the pill.
point $((X - 60)) $((Y + HEIGHT / 2))
sleep 0.5
click
sleep 1
check T12C "a click beside the pill goes through" '[ "$(count)" = 2 ]' "presses under the island: $(count)"

# On the pill, the island takes it (and opens): nothing reaches the window under it.
reach "$px" $((Y + HEIGHT / 2))
sleep 0.3
click
sleep 1
check T12D "a click on the pill stays with the island" '[ "$(count)" = 2 ]' "presses under the island: $(count)"
check T12E "which opens" 'wait_for 5 "is_open $w"' "$(pill "$w"; echo "${WIDTH}x$HEIGHT")"
shot click-through

# Open, the panel takes the pointer and what is around it still doesn't.
pill "$w"
point $((X + WIDTH / 2)) $((Y + HEIGHT + 60))
sleep 0.5
click
sleep 1
check T12F "open, a click under the panel goes through" '[ "$(count)" = 3 ]' "presses under the island: $(count)"
kill "$target" 2>/dev/null
wait 2>/dev/null
rm -f "$presses"
fold_island
