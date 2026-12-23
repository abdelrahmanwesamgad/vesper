# The person in front of a test desktop without a monitor: has a keyboard and a mouse, without which no window becomes
# active, and says yes to the desktop's own questions.
import time
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib

NAME = "org.gnome.Mutter.RemoteDesktop"
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
def call(path, interface, method, args=None):
    return bus.call_sync(NAME, path, interface, method, args, None, 0, 5000, None).unpack()
session = call("/org/gnome/Mutter/RemoteDesktop", NAME, "CreateSession")[0]
call(session, NAME + ".Session", "Start")
def key(sym):
    for down in (True, False):
        call(session, NAME + ".Session", "NotifyKeyboardKeysym", GLib.Variant("(ub)", (sym, down)))
key(0xFFE1)  # Shift
call(session, NAME + ".Session", "NotifyPointerMotionRelative", GLib.Variant("(dd)", (5.0, 5.0)))

def children(x):
    return [c for c in (x.get_child_at_index(i) for i in range(x.get_child_count())) if c]
def below(x, depth=0):
    yield x
    if depth < 30:
        for c in children(x):
            yield from below(c, depth + 1)

Atspi.init()
told = set()
while True:
    time.sleep(0.5)
    for app in children(Atspi.get_desktop(0)):
        shell = app.get_name() == "gnome-shell"  # some questions are its own
        if not shell and "portal" not in (app.get_name() or ""):
            continue
        for window in children(app):
            try:
                parts = [(x, x.get_role_name(), x.get_name() or "", x.get_state_set()) for x in below(window)]
                if not shell and window.get_name() not in told:
                    told.add(window.get_name())
                    print("sees", window.get_name(), [(role, name) for _, role, name, _ in parts if name], flush=True)
                for x, role, name, state in parts:
                    on = state.contains(Atspi.StateType.CHECKED) or state.contains(Atspi.StateType.PRESSED)
                    if not shell and not on and x.get_n_actions() and ("Interaction" in name or role == "toggle button"):
                        print("switches on", role, name, x.do_action(0), flush=True)
                for x, role, name, state in parts:
                    if "button" not in role or name not in ("Share", "Allow") or not state.contains(Atspi.StateType.SHOWING):
                        continue
                    if x.get_n_actions():
                        time.sleep(0.5)
                        print("presses", name, x.do_action(0), flush=True)
                    else:  # Tab goes from button to button
                        for _ in range(5):
                            if x.get_state_set().contains(Atspi.StateType.FOCUSED):
                                break
                            key(0xFF09)
                            time.sleep(0.3)
                        print("presses", name, x.get_state_set().contains(Atspi.StateType.FOCUSED), flush=True)
                        key(0xFF0D)
                    time.sleep(1)
            except Exception as e:  # a window that is closing
                if str(e) not in told:
                    told.add(str(e))
                    print("error", e, flush=True)
