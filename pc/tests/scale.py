# the monitor of a GNOME session without a screen gets another scale: python3 scale.py 1.5
import sys
from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
def call(method, what):
    name = "org.gnome.Mutter.DisplayConfig"
    return bus.call_sync(name, "/" + name.replace(".", "/"), name, method, what, None, 0, -1, None)
serial, monitors, logical, about = call("GetCurrentState", None).unpack()
(connector, *_), modes, _ = monitors[0]
mode = next(m for m in modes if m[6].get("is-current"))
scale = min(mode[5], key=lambda s: abs(s - float(sys.argv[1])))
print("possible:", [round(s, 2) for s in mode[5]], "now:", scale, "mode:", mode[0], "layout:", about.get("layout-mode"))
call("ApplyMonitorsConfig", GLib.Variant("(uua(iiduba(ssa{sv}))a{sv})", (serial, 1, [(0, 0, scale, 0, True, [(connector, mode[0], {})])], {})))
