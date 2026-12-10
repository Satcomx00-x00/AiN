# shellcheck shell=bash disable=SC2016  # check/wait_for evaluate their single-quoted conditions later
# Clicking tabs keeps the island open, and shows their widget.
ensure_app
w=$(island)
for t in stats clipboard media more; do
  tab "$t"
  pill "$w"
  check "T10-$t" "stays open after a click on the $t tab" '[ "$HEIGHT" -gt 100 ]' "${WIDTH}x$HEIGHT"
  check "T10-$t-alive" "the app lives through the click on the $t tab" 'app_alive' "$(app_log | tail -3 | tr '\n' ' ')"
  shot "tab-$t"
  look "T10-$t-shown" "the $t tab shows its widget (more: the list of the widgets the bar has no room for)" "tab-$t"
done
fold_island
