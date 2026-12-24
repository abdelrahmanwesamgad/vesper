# Leaves GNOME in the middle of a capital letter: a program that presses one and is gone before it lets go.
from gi.repository import Gio, GLib

bus = Gio.bus_get_sync(Gio.BusType.SESSION)
NAME = "org.gnome.Mutter.RemoteDesktop"


def call(path, interface, method, args=None):
    return bus.call_sync(NAME, path, interface, method, args, None, Gio.DBusCallFlags.NONE, 5000).unpack()


(session,) = call("/org/gnome/Mutter/RemoteDesktop", NAME, "CreateSession")
call(session, NAME + ".Session", "Start")
call(session, NAME + ".Session", "NotifyKeyboardKeysym", GLib.Variant("(ub)", (ord("A"), True)))
call(session, NAME + ".Session", "Stop")
