# shellcheck shell=bash disable=SC2016  # check/wait_for evaluate their single-quoted conditions later
# timeout: 400
# The command palette, as a launcher: its shortcut opens the popup with the keyboard in its search
# field, typing finds an app among the desktop's entries, Enter starts it and closes the popup.
ensure_app
editor_close
opened=
for _ in 1 2; do
  snapshot_windows
  NEW_WINDOW=
  chord "$KEY_SPACE" "$KEY_SUPER" "$KEY_ALT"
  if wait_new_window 8; then opened=$NEW_WINDOW; break; fi
done
check P01 "Super+Alt+Space opens the command palette" '[ -n "$opened" ] && [ "$(window_role "$opened")" = popup ]' \
  "$([ -n "$opened" ] && wgeom "$opened" && echo "a window ${WW}x$WH at $WX,$WY" || echo "no window"): $(app_log | tail -2 | tr '\n' ' ')"
[ -n "$opened" ] || return 0
sleep 1
shot palette
look P02 "the palette: a search field with the caret in it, over a list of apps and commands" palette
# "text": the same keys on QWERTY and AZERTY. The Text Editor is the only app of that name here.
keys "$KEY_T"; keys "$KEY_E"; keys "$KEY_X"; keys "$KEY_T"
sleep 1.5
shot palette-typed
look P03 "the search field reads \"text\" and the list starts with Text Editor" palette-typed
keys "$KEY_ENTER"
wait_window_gone 5 "$opened" || true
check P04 "Enter closes the palette" '! window_visible "$opened"' "still visible"
check P05 "and starts the app it found: the Text Editor" 'wait_for 30 "pgrep -x gnome-text-edit >/dev/null"' \
  "no gnome-text-editor process: $(app_log | tail -3 | tr '\n' ' ')"
sleep 3
shot palette-launched
look P06 "the Text Editor's window is open" palette-launched
editor_close
pkill -x gnome-text-edit 2>/dev/null

# Escape leaves it without doing anything, and gives the keyboard back.
snapshot_windows
NEW_WINDOW=
chord "$KEY_SPACE" "$KEY_SUPER" "$KEY_ALT"
if wait_new_window 8; then
  keys "$KEY_ESC"
  wait_window_gone 5 "$NEW_WINDOW" || true
  check P07 "Esc closes the palette" '! window_visible "$NEW_WINDOW"' "still visible"
else
  check P07 "Esc closes the palette" 'false' "the palette didn't open a second time"
fi
check P08 "the island is the only window left" '[ "$(window_count)" = 1 ]' "$(app_windows | tr '\n\t' '; ')"
check P09 "the app lived through it" 'app_alive' "$(app_log | tail -3 | tr '\n' ' ')"
