# shellcheck shell=bash disable=SC2016  # check/wait_for evaluate their single-quoted conditions later
# The island opens under the pointer and folds when it leaves.
ensure_app
w=$(island)
fold_island
open_island
pill "$w"
check T08 "opens on hover" '[ "$HEIGHT" -gt 100 ]' "${WIDTH}x$HEIGHT"
check T09 "still centered when open" '[ $((X + WIDTH / 2 - SW / 2)) -ge -2 ] && [ $((X + WIDTH / 2 - SW / 2)) -le 2 ]' "x=$X w=$WIDTH"
check T09B "open, the input covers the panel" '[ "$WIDTH" -ge "$PANEL_W" ]' "${WIDTH}x$HEIGHT"
shot open
look T09C "the open island shows its tab bar, the gear and the power button, and a tab's widget" open
fold_island
pill "$w"
check T11 "folds when the pointer leaves" '[ "$HEIGHT" -le 50 ]' "${WIDTH}x$HEIGHT"
