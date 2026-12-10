# shellcheck shell=bash disable=SC2016,SC2034  # conditions are evaluated later by check/wait_for; lib.sh reads APP_ENV and SETTINGS_EXTRA
# Dates and times read as the session's locale has them (LC_ALL, LC_TIME, LANG): French day and
# month names and a 24-hour clock under fr_FR, whatever the desktop's own language. The Clock tab
# is opened by the development hook, which also holds the island open for the screenshot.
APP_ENV=(LC_TIME=fr_FR.UTF-8 AIN_TRY_TAB=clock)
start_app
APP_ENV=()
w=$(island)
check L01 "AIN_TRY_TAB opens the island on a tab without the pointer" '[ -n "$w" ] && is_open "$w"' "$(pill "$w"; echo "${WIDTH}x$HEIGHT") $(app_log | tail -2 | tr '\n' ' ')"
sleep 1
shot locale-fr
look L02 "the Clock tab is open: the time on a 24-hour clock (no AM/PM), the date in French (\"jeudi 10 décembre\"-like)" locale-fr
# The hook holds it open whatever the pointer does.
point $((SW / 2)) $((SH - 200))
sleep 2
check L03 "it stays open with the pointer away" 'is_open "$w"' "$(pill "$w"; echo "${WIDTH}x$HEIGHT")"
# The next test gets an island that folds.
stop_app
