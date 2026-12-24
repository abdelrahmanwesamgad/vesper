# Leaves GNOME in the middle of a capital letter: a program that presses one and is gone before it lets go, three times.
from gi.repository import Gio, GLib

bus = Gio.bus_get_sync(Gio.BusType.SESSION)
NAME = "org.gnome.Mutter.RemoteDesktop"


def call(path, interface, method, args=None):
    return bus.call_sync(NAME, path, interface, method, args, None, Gio.DBusCallFlags.NONE, 5000).unpack()


for _ in range(3):  # GNOME counts them
    (session,) = call("/org/gnome/Mutter/RemoteDesktop", NAME, "CreateSession")
    call(session, NAME + ".Session", "Start")
    call(session, NAME + ".Session", "NotifyKeyboardKeysym", GLib.Variant("(ub)", (ord("A"), True)))
    call(session, NAME + ".Session", "Stop")
