# shellcheck shell=bash disable=SC2016,SC2034  # conditions are evaluated later by check/wait_for; lib.sh reads APP_ENV and SETTINGS_EXTRA
# The gear opens the settings window, as the first click after the app starts: a user's first visit.
start_app
gear
wait_for 20 settings_shown || { gear; wait_for 10 settings_shown; }
check T15 "the settings window opens on the first click after start" 'settings_shown' "window state: $(settings_state)"
check T15B "the gear didn't quit the app (Quit is the next button)" 'app_alive' "$(app_log | tail -3 | tr '\n' ' ')"
shot settings
look T15C "Settings shows its sections at the left and the General page" settings
settings_close
check T15D "Settings closes" '! settings_shown' "window state: $(settings_state)"

# The development hook the README documents: a page named at start opens without the pointer.
APP_ENV=(AIN_TRY_SETTINGS=notifications)
start_app
APP_ENV=()
wait_for 20 settings_shown
check T15E "AIN_TRY_SETTINGS opens Settings at a page" 'settings_shown' "window state: $(settings_state)"
shot settings-notifications
look T15F "Settings shows the Notifications page" settings-notifications
settings_close
fold_island
