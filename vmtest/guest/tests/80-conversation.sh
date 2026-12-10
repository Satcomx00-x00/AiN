# shellcheck shell=bash disable=SC2016,SC2034  # conditions are evaluated later by check/wait_for; lib.sh reads APP_ENV and SETTINGS_EXTRA
# timeout: 600
# Conversation on a computer without PersonaPlex (no NVIDIA GPU, no internet): the tab says why it
# can't talk instead of failing silently, Settings offers the install, and an install that can't
# work here says why; the app lives through all of it.
alive() { app_running && [ -n "$(island)" ]; }
# In the open panel, from its top left (panel_origin): the tab's round Talk button, at the left of
# its first row, and its Settings chip, at the right of the same row. The row is 44 px tall, under
# the panel's head (crates/ain/src/widgets/dictation.rs `head`, persona.rs).
TALK_DX=38 TALK_DY=${TALK_DY:-98} CHIP_DX=364

start_app
tab persona
check T30 "the Conversation tab opens" 'is_open "$(island)"' "$(pill "$(island)"; echo "${WIDTH}x$HEIGHT")"
shot conversation
look T31 "Conversation shows its Talk button, what it does, a Settings chip and PersonaPlex's card" conversation

# Talk, with nothing installed: a reason on the tab, not a crash.
panel_origin
hover_click $((PX + TALK_DX)) $((PY + TALK_DY))
sleep 3
check T32 "pressing Talk without PersonaPlex keeps the app running" 'alive' "$(app_log | tail -3 | tr '\n' ' ')"
shot conversation-talk
look T33 "the tab says PersonaPlex isn't installed (or why it can't talk)" conversation-talk

# Its Settings chip leads to Conversation's page in Settings.
open_island_sure
panel_origin
hover_click $((PX + CHIP_DX)) $((PY + TALK_DY))
wait_for 15 settings_shown
check T34 "the tab's Settings chip opens Settings" 'settings_shown' "window state: $(settings_state); $(app_log | tail -2 | tr '\n' ' ')"
if ! settings_shown; then
  # Without the chip, the page is still what the rest looks at.
  settings_close
  APP_ENV=(AIN_TRY_SETTINGS=widgets:persona)
  restart_app
  APP_ENV=()
  wait_for 20 settings_shown
fi
fold_island
s=$(settings_window)
# One size and place for what follows, the page scrolled to its end: PersonaPlex's row, with its
# Install button, is the last thing on it.
[ -n "$s" ] && xdotool windowsize "$s" 1100 640 && xdotool windowmove "$s" 90 60 && sleep 2
shot conversation-settings
look T35 "Settings shows Conversation's page: its shortcut, voice, persona and Hugging Face token" conversation-settings

# Install, offline and without uv or a Python PyTorch supports: it must say why, and the app live on.
if [ -n "$s" ]; then
  wgeom "$s"
  echo "settings window geometry: $WX $WY ${WW}x$WH" >&2
  point $((WX + 700)) $((WY + 400))
  sleep 0.3
  wheel -60
  # A desktop without a keyring (these VMs log in without a password) says so in a toast at the
  # window's bottom right, over the button: its Close first, at the toast's top right.
  point $((WX + 1061)) $((WY + 511))
  sleep 0.4
  click
  sleep 1.2
  shot conversation-settings-end
  look T35B "the page's end: Engine \"On this computer\", then PersonaPlex, not installed, with Show folder and Install" conversation-settings-end
  # The Install button, at the right of PersonaPlex's row: where it is in the window at 1100x640.
  point $((WX + ${INSTALL_DX:-968})) $((WY + ${INSTALL_DY:-591}))
  sleep 0.5
  click
  sleep 10
  shot conversation-install
  look T36 "PersonaPlex's row says the install is under way or why it failed (with Retry), or a toast does" conversation-install
  check T37 "an install that can't work keeps the app running" 'alive' "$(app_log | tail -5 | tr '\n' ' ')"
  check T38 "Settings still open after the install was asked for" 'settings_shown'
  check T39 "nothing was downloaded: PersonaPlex's folder holds no environment"     '[ "$(du -sm ~/.local/share/dev.satcom.ain/models/personaplex 2>/dev/null | cut -f1)0" -lt 500 ]'     "$(du -sh ~/.local/share/dev.satcom.ain/models/personaplex 2>/dev/null)"
fi
echo "app log, last lines: $(app_log | tail -8 | tr '\n' '|')" >&2

settings_close
fold_island
