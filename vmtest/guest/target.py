"""A window that says what reaches it, for the tests that click *through* one of AiN's see-through
windows: an X11 window (as AiN's are on GNOME) at a given place, which appends a line to a file
for every pointer press it gets.

    target.py LOG X Y WIDTH HEIGHT [SECONDS]

It writes "ready" once it is on screen, then "press X Y" (in its own coordinates) for each press.
"""
import sys

import gi

gi.require_version("Gdk", "3.0")
gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

log, x, y, width, height = sys.argv[1], *map(int, sys.argv[2:6])
seconds = int(sys.argv[6]) if len(sys.argv) > 6 else 60


def say(line: str) -> None:
    with open(log, "a", encoding="utf-8") as f:
        f.write(line + "\n")


def pressed(_widget: Gtk.Widget, event: Gdk.EventButton) -> bool:
    say(f"press {int(event.x)} {int(event.y)}")
    return True


window = Gtk.Window(title="vmtest target")
window.set_decorated(False)
window.set_default_size(width, height)
window.add_events(Gdk.EventMask.BUTTON_PRESS_MASK)
window.connect("button-press-event", pressed)
window.connect("destroy", Gtk.main_quit)
window.show_all()
window.move(x, y)
GLib.timeout_add(600, lambda: say("ready") or False)
GLib.timeout_add_seconds(seconds, Gtk.main_quit)
Gtk.main()
