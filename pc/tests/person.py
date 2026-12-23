# The person in front of a test desktop without a monitor: has a keyboard and a mouse, without which no window becomes
# active, and says yes to the desktop's own questions.
import os, sys, time
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib

NAME = "org.gnome.Mutter.RemoteDesktop"
GNOME = "GNOME" in os.environ["XDG_CURRENT_DESKTOP"]  # KDE needs no hands: its windows become active without
YES = ("Share", "Allow", "Add") if GNOME else ("Approve", "Allow", "OK")
NO = ("Deny", "Cancel")  # KDE's, as long as there is a file <argument>.no
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
def call(path, interface, method, args=None):
    return bus.call_sync(NAME, path, interface, method, args, None, 0, 5000, None).unpack()
def key(*syms):
    for down in (True, False):
        for sym in syms:
            call(session, NAME + ".Session", "NotifyKeyboardKeysym", GLib.Variant("(ub)", (sym, down)))
def sit_down():
    global session
    session = call("/org/gnome/Mutter/RemoteDesktop", NAME, "CreateSession")[0]
    call(session, NAME + ".Session", "Start")
    key(0xFFE1)  # Shift
    call(session, NAME + ".Session", "NotifyPointerMotionRelative", GLib.Variant("(dd)", (5.0, 5.0)))
def still_there():
    try:
        return call(session, "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", (NAME + ".Session", "SessionId")))
    except GLib.Error:
        return False
if GNOME:
    sit_down()

def children(x):
    for i in range(x.get_child_count()):
        try:
            if c := x.get_child_at_index(i):
                yield c
        except GLib.Error:  # just gone
            pass
def below(x, depth=0):
    try:
        yield x, x.get_role_name(), x.get_name() or "", x.get_state_set()
        if depth < 30:
            for c in children(x):
                yield from below(c, depth + 1)
    except GLib.Error:
        pass

def actions(x):
    try:
        return x.get_n_actions()
    except GLib.Error:  # GNOME 50 says so of its own buttons
        return 0

Atspi.init()
told = set()
while True:
    time.sleep(0.5)
    if GNOME and not still_there():  # the lock screen takes these away, unlike real ones
        try:
            sit_down()
            print("has a keyboard again", flush=True)
        except GLib.Error:
            continue
    if len(sys.argv) > 1 and os.path.exists(sys.argv[1]):  # asked to press the talk shortcut
        os.remove(sys.argv[1])
        key(0xFFE3, 0xFFE9, 0x20)
        print("presses ctrl+alt+space", flush=True)
    for app in children(Atspi.get_desktop(0)):
        try:
            called = app.get_name() or ""
        except GLib.Error:  # just gone
            continue
        shell = called == "gnome-shell"  # some questions are its own
        if not shell and not any(w in called.lower() for w in ("portal", "shortcut")):
            continue
        for window in children(app):
            try:
                parts = list(below(window))
                if not shell and window.get_name() not in told:
                    told.add(window.get_name())
                    print("sees", window.get_name(), [(role, name) for _, role, name, _ in parts if name], flush=True)
                if "shortcut" in called.lower() and os.path.exists(sys.argv[1] + ".no"):
                    time.sleep(1)  # reads it
                    key(0xFF1B)  # Esc
                    print("closes", window.get_name(), flush=True)
                    continue
                for x, role, name, state in parts:
                    on = state.contains(Atspi.StateType.CHECKED) or state.contains(Atspi.StateType.PRESSED)
                    if not shell and not on and actions(x) and ("Interaction" in name or role == "toggle button"):
                        print("switches on", role, name, x.do_action(0), flush=True)
                words = NO if not GNOME and os.path.exists(sys.argv[1] + ".no") else YES
                for x, role, name, state in parts:
                    if "button" not in role or name not in words or not state.contains(Atspi.StateType.SHOWING):
                        continue
                    if actions(x):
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
