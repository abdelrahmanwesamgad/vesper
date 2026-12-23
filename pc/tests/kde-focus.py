# Says which element in the active window has the keyboard; without one, the keys go nowhere.
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

def on(x, state):
    return x.get_state_set().contains(state)
def focused(x):
    if on(x, Atspi.StateType.FOCUSED):
        return x
    return next(filter(None, map(focused, children(x))), None) if on(x, Atspi.StateType.SHOWING) else None
def children(x):
    return filter(None, (x.get_child_at_index(i) for i in range(x.get_child_count())))

Atspi.init()
for app in children(Atspi.get_desktop(0)):
    try:
        for window in children(app):
            if on(window, Atspi.StateType.ACTIVE) and (x := focused(window)):
                print(app.get_name(), x.get_role_name())
                raise SystemExit
    except GLib.Error:  # just gone
        pass
raise SystemExit("nothing has the keyboard")
