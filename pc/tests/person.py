# The person in front of a test desktop: says yes to the desktop's own question about the keyboard and the mouse.
import time
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi
Atspi.init()

def children(x):
    return [c for c in (x.get_child_at_index(i) for i in range(x.get_child_count())) if c]
def below(x, depth=0):
    yield x
    if depth < 30:
        for c in children(x):
            yield from below(c, depth + 1)

while True:
    time.sleep(0.5)
    try:
        for app in children(Atspi.get_desktop(0)):
            if "portal" not in (app.get_name() or "") and app.get_name() != "gnome-shell":  # some questions are the shell's own
                continue
            for window in children(app):
                parts = [(x, x.get_role_name(), x.get_name() or "", x.get_state_set()) for x in below(window)]
                for x, role, name, state in parts:
                    on = state.contains(Atspi.StateType.CHECKED) or state.contains(Atspi.StateType.PRESSED)
                    if app.get_name() != "gnome-shell" and x.get_n_actions() and not on and (role == "check box" and "Interaction" in name or role == "toggle button"):
                        print("switches on", role, name, x.do_action(0), flush=True)
                time.sleep(0.5)
                for x, role, name, state in parts:
                    if "button" in role and name in ("Share", "Allow") and state.contains(Atspi.StateType.SHOWING):
                        print("presses", name, x.do_action(0) if x.get_n_actions() else "NO ACTION", flush=True)
                        time.sleep(1)
    except Exception as e:
        print("error", e, flush=True)
