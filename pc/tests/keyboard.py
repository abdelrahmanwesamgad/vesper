# A keyboard for a Wayland screen that has none, as long as this runs: without one no window becomes active.
import time
from gi.repository import Gio, GLib
NAME = "org.gnome.Mutter.RemoteDesktop"
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
def call(path, interface, method, args=None):
    return bus.call_sync(NAME, path, interface, method, args, None, 0, 5000, None).unpack()
session = call("/org/gnome/Mutter/RemoteDesktop", NAME, "CreateSession")[0]
call(session, NAME + ".Session", "Start")
for down in (True, False):
    call(session, NAME + ".Session", "NotifyKeyboardKeysym", GLib.Variant("(ub)", (0xFFE1, down)))  # Shift
time.sleep(300)
