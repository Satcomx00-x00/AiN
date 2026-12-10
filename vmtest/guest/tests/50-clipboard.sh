# shellcheck shell=bash disable=SC2016,SC2034  # conditions are evaluated later by check/wait_for; lib.sh reads APP_ENV and SETTINGS_EXTRA
# timeout: 400
# What a native Wayland app copies lands in the clipboard history, text and pictures (AiN reads
# the clipboard as an X11 client there), and the history's popup puts a clip back on the clipboard.
# Pasting it for the user is left off: on GNOME that goes through the RemoteDesktop portal, which
# asks in a dialog of its own.
SETTINGS_EXTRA='{"options":{"clipboard":{"paste":false}}}'
start_app
SETTINGS_EXTRA=
text="vmtest Wayland copy $(date +%H%M%S)"
copy_wayland "$text"
sleep 1
tab clipboard
shot clipboard
look T13 "the clipboard tab lists \"$text\"" clipboard
fold_island

# A picture: 120x80, one colour. The history looks for pictures every two seconds.
copy_image_wayland 120 80 &
copier=$!
sleep 4
tab clipboard
shot clipboard-image
look T13B "the clipboard tab lists a picture first (a pink rectangle, 120 × 80), above the text" clipboard-image
fold_island
wait "$copier" 2>/dev/null
sleep 1
# Something else on the clipboard meanwhile: only the history still has the picture.
copy_x11 "vmtest filler"
wait_for 10 '[ "$(clipboard_text)" = "vmtest filler" ]'
check T13C "the clipboard holds no picture once something else was copied" '! clipboard_image >/dev/null' "the clipboard still holds $(clipboard_image)"
sleep 3

# The popup lists the newest first: the filler, the picture, then the first text. Down then Enter
# puts the picture back on the clipboard.
if shortcut_popup; then
  sleep 1
  shot clipboard-popup
  look T13D "the clipboard popup, the caret in its search field: \"vmtest filler\", the picture, then \"$text\"" clipboard-popup
  keys "$KEY_DOWN"
  sleep 0.3
  keys "$KEY_ENTER"
  wait_window_gone 5 "$SHORTCUT_WINDOW" || true
  check T13E "choosing a clip closes the popup" '! window_visible "$SHORTCUT_WINDOW"' "still visible"
  SHORTCUT_WINDOW=
  check T13F "the picture is back on the clipboard, whole" 'wait_for 8 "[ \"\$(clipboard_image)\" = 120x80 ]"' "the clipboard holds: $(clipboard_image || echo no picture), text \"$(clipboard_text)\" $(app_log | grep -i clip | tail -2 | tr '\n' ' ')"
  # The picture leads now, then the filler, then the text: Down twice.
  if shortcut_popup; then
    sleep 0.6
    keys "$KEY_DOWN"
    sleep 0.3
    keys "$KEY_DOWN"
    sleep 0.3
    keys "$KEY_ENTER"
    wait_window_gone 5 "$SHORTCUT_WINDOW" || true
    SHORTCUT_WINDOW=
    check T13G "the text is back on the clipboard" 'wait_for 8 "[ \"\$(clipboard_text)\" = \"\$text\" ]"' "the clipboard holds: $(clipboard_text)"
  else
    check T13G "the text is back on the clipboard" 'false' "the popup didn't open a second time"
  fi
else
  check T13D "Super+Shift+B opens the clipboard popup" 'false' "no popup after the shortcut"
fi
check T13H "the app lived through it" 'app_alive' "$(app_log | tail -3 | tr '\n' ' ')"
