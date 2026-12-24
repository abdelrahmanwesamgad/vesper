"""Helpers of agents-cases.sh, on Linux, Windows and the Mac.
python agents.py raw <line>                        one line of JSON to the server's socket or pipe, as any program could
python agents.py mcp <vesper> <command>            a whole MCP talk with `vesper mcp`, calling vesper_do once
python agents.py field <file> <key>                one field of an answer
python agents.py where | listening                 the socket or pipe; exit 0 if it is there
python agents.py question|allow|cancel|avatar      the owner at a Windows or Linux desktop (BAT_X, BAT_Y: the avatar)
python agents.py say <words>                       the owner types a command of his own
python agents.py type <words>                      the owner types where the keyboard is
python agents.py uid                               Unix: who runs this helper
python agents.py copyall                           the owner selects all, copies it and lets the selection go
python agents.py app                               the program of the window in front
python agents.py front                             the title of the window in front
python agents.py window <title>                    exit 0 if a window with this title is on the screen
python agents.py raise <title>                     Windows: a click on that window's title, so that it gets the keyboard
python agents.py menus                             how many menus are open (Linux: windows that no manager places)
python agents.py escape                            Windows: Esc, once
python agents.py menu                              Windows: Alt+F in the window in front
python agents.py yellow [question|vesper]          thousandths that are yellow: the screen, the question, Vesper's small windows
python agents.py start <program> [arguments]       Windows: starts it without the shell and prints its pid
python agents.py windows                           Windows: every visible window with a title: title, class, program
python agents.py paging-dialog                     Windows: closes the "temporary paging file" box of GitHub's machine
python agents.py other-window                      a window "Other app", no dialog, with a History menu (a private menu)
python agents.py password-window <secret> [file]   Linux: a password field with Edit > Paste; the file is written when it changes
python agents.py button-window <file>              Linux: a button over the other windows that writes the file"""
import json, os, re, shutil, subprocess, sys, threading, time

WINDOWS = sys.platform == "win32"


def where():
    if WINDOWS:
        sid = subprocess.run(["whoami", "/user", "/fo", "csv", "/nh"], capture_output=True, text=True).stdout.strip().split(",")[-1].strip('"')
        return "\\\\.\\pipe\\vesper-agents-" + sid
    if sys.platform == "darwin":
        return os.path.expanduser("~/Library/Application Support/Vesper/agents.sock")
    run = os.environ.get("XDG_RUNTIME_DIR")
    return os.path.join(run, "vesper/agents.sock") if run else os.path.expanduser("~/.local/share/vesper/agents.sock")


def listening():  # opening a pipe would use it up, so it is looked up by name
    return where().split("\\")[-1] in os.listdir("\\\\.\\pipe\\") if WINDOWS else os.path.exists(where())


def raw(line, path):
    print("connecting", flush=True)  # tells a refusal from a helper that never ran
    try:
        if WINDOWS:
            with open(path, "r+b", buffering=0) as f:
                f.write(line.encode() + b"\n")
                print(f.readline().decode() or "closed")
        else:
            import socket
            s = socket.socket(socket.AF_UNIX)
            s.settimeout(20)
            s.connect(path)
            s.sendall(line.encode() + b"\n")
            print(s.makefile("rb").readline().decode() or "closed")
    except OSError as e:
        print("refused:", type(e).__name__)


def mcp(vesper, command):
    p = subprocess.Popen([vesper, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8")
    threading.Timer(90, p.kill).start()

    def send(method, params=None, id=None):
        m = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            m["params"] = params
        if id is not None:
            m["id"] = id
        p.stdin.write(json.dumps(m) + "\n")
        p.stdin.flush()
        while id is not None:
            line = p.stdout.readline()
            if not line:
                sys.exit("no answer to " + method)
            answer = json.loads(line)  # nothing but JSON-RPC may come out
            assert answer["jsonrpc"] == "2.0", line
            if answer.get("id") == id:
                return answer

    hello = send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "e2e-mcp", "version": "1"}}, 1)
    print("protocol", hello["result"]["protocolVersion"])
    send("notifications/initialized")
    print("ping", "result" in send("ping", id=2))
    print("tools", " ".join(sorted(t["name"] for t in send("tools/list", id=3)["result"]["tools"])))
    print("unknown", "error" in send("no/such", id=4))
    done = send("tools/call", {"name": "vesper_do", "arguments": {"text": command, "limit": 60}}, 5)["result"]
    print("isError", bool(done.get("isError")))
    print(" ".join(c.get("text", "") for c in done["content"]))
    p.stdin.close()
    p.wait()


# The owner. Vesper's windows have no names: the question is the one 420 wide and higher than its 48 high bar.
def question():
    """(left, top, width, height, scale) of the question on the screen, or None."""
    if WINDOWS:
        import ctypes
        from ctypes import wintypes
        u, k = ctypes.windll.user32, ctypes.windll.kernel32
        u.SetProcessDPIAware()
        s, found = u.GetDpiForSystem() / 96, []

        def look(h, _):
            r, pid, name, size = wintypes.RECT(), wintypes.DWORD(), ctypes.create_unicode_buffer(600), wintypes.DWORD(600)
            u.GetWindowRect(h, ctypes.byref(r))
            u.GetWindowThreadProcessId(h, ctypes.byref(pid))
            process = k.OpenProcess(0x1000, False, pid.value)
            k.QueryFullProcessImageNameW(process, 0, name, ctypes.byref(size))
            k.CloseHandle(process)
            w, high = r.right - r.left, r.bottom - r.top
            if u.IsWindowVisible(h) and name.value.lower().endswith("vesper.exe") and abs(w - 420 * s) < 3 and high > 90 * s:
                found.append((r.left, r.top, w, high, s))
            return True

        u.EnumWindows(ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)(look), 0)
        return found[0] if found else None
    tree = subprocess.run(["xwininfo", "-root", "-children"], capture_output=True, text=True).stdout
    for window, h, x, y in re.findall(r"^\s+(0x[0-9a-f]+) .* 420x(\d+)\+-?\d+\+-?\d+\s+\+(-?\d+)\+(-?\d+)", tree, re.M):
        if int(h) > 90 and "IsViewable" in subprocess.run(["xwininfo", "-id", window], capture_output=True, text=True).stdout:
            return int(x), int(y), 420, int(h), 1
    return None


def click(x, y):
    if WINDOWS:
        import ctypes
        u = ctypes.windll.user32
        u.SetProcessDPIAware()
        u.SetCursorPos(int(x), int(y))
        time.sleep(0.2)
        for flag in (2, 4):  # left down, left up
            u.mouse_event(flag, 0, 0, 0, 0)
            time.sleep(0.1)
    else:
        subprocess.run(["xdotool", "mousemove", str(int(x)), str(int(y)), "sleep", "0.2", "click", "1"], check=True)


def answer(allow):
    q = question()
    if not q:
        sys.exit("no question on the screen")
    x, y, w, h, s = q
    time.sleep(1)  # Allow takes no click in the first 0.8 s
    click(x + (348 if allow else 244) * s, y + h - 32 * s)  # where paint::question puts the two buttons


def avatar():
    click(int(os.environ["BAT_X"]), int(os.environ["BAT_Y"]))


def say(words):
    avatar()
    time.sleep(1)
    type_words(words)
    if WINDOWS:
        import ctypes
        for up in (0, 2):
            ctypes.windll.user32.keybd_event(13, 0, up, 0)
    else:
        subprocess.run(["xdotool", "key", "Return"], check=True)


def type_words(words):
    if WINDOWS:
        import ctypes
        for c in words:
            for up in (0, 2):
                send_unicode(ord(c), 4 | up)  # 4: the character itself
            time.sleep(0.02)
    else:
        subprocess.run(["xdotool", "type", "--delay", "20", words], check=True)


def send_unicode(scan, flags):  # keybd_event cannot send a character, SendInput can
    import ctypes

    class Key(ctypes.Structure):
        _fields_ = [("vk", ctypes.c_ushort), ("scan", ctypes.c_ushort), ("flags", ctypes.c_uint), ("time", ctypes.c_uint), ("extra", ctypes.c_void_p)]

    class Input(ctypes.Structure):
        class U(ctypes.Union):
            _fields_ = [("key", Key), ("pad", ctypes.c_byte * 32)]
        _fields_ = [("type", ctypes.c_uint), ("u", U)]

    i = Input(1)
    i.u.key = Key(0, scan, flags, 0, None)
    ctypes.windll.user32.SendInput(1, ctypes.byref(i), ctypes.sizeof(i))


def grab(x, y, w, h):
    """Windows: the area of the screen as BGRA bytes, rows from the top."""
    import ctypes
    from ctypes import wintypes
    u, g = ctypes.windll.user32, ctypes.windll.gdi32
    u.GetDC.restype = g.CreateCompatibleDC.restype = g.CreateCompatibleBitmap.restype = g.SelectObject.restype = ctypes.c_void_p
    g.CreateCompatibleDC.argtypes = [ctypes.c_void_p]
    g.CreateCompatibleBitmap.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
    g.SelectObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    g.BitBlt.argtypes = [ctypes.c_void_p] + [ctypes.c_int] * 4 + [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, wintypes.DWORD]
    g.GetDIBits.argtypes = [ctypes.c_void_p, ctypes.c_void_p, wintypes.UINT, wintypes.UINT, ctypes.c_void_p, ctypes.c_void_p, wintypes.UINT]
    u.ReleaseDC.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    g.DeleteObject.argtypes = g.DeleteDC.argtypes = [ctypes.c_void_p]
    screen = u.GetDC(None)
    copy = g.CreateCompatibleDC(screen)
    bitmap = g.CreateCompatibleBitmap(screen, w, h)
    g.SelectObject(copy, bitmap)
    g.BitBlt(copy, 0, 0, w, h, screen, x, y, 0x40CC0020)  # SRCCOPY | CAPTUREBLT
    info = (ctypes.c_int32 * 10)(40, w, -h, 1 | 32 << 16)  # BITMAPINFOHEADER; a negative height: top row first
    data = ctypes.create_string_buffer(4 * w * h)
    got = g.GetDIBits(copy, bitmap, 0, h, data, info, 0)
    g.DeleteObject(bitmap)
    g.DeleteDC(copy)
    u.ReleaseDC(None, screen)
    if got != h:
        raise OSError("the screen cannot be read")
    return data.raw


def yellow(x, y, w, h):
    is_yellow = lambda r, g, b: r > 200 and g > 160 and b < 110
    spots = [(i, j) for j in range(0, h, 5) for i in range(0, w, 5)]
    if WINDOWS:
        data = grab(x, y, w, h)
        def rgb(i, j):
            o = 4 * (j * w + i)
            return data[o + 2], data[o + 1], data[o]
    else:
        import gi
        gi.require_version("Gdk", "3.0")
        from gi.repository import Gdk
        shot = Gdk.pixbuf_get_from_window(Gdk.get_default_root_window(), x, y, w, h)
        data, step, row = shot.get_pixels(), shot.get_n_channels(), shot.get_rowstride()
        def rgb(i, j):
            return data[j * row + i * step:j * row + i * step + 3]
    return 1000 * sum(is_yellow(*rgb(i, j)) for i, j in spots) // len(spots)


def vesper_windows():
    """(left, top, width, height) of the small windows of Vesper on the screen: the avatar, the pill."""
    wide, found = screen_size()[0] * 0.8, []
    if WINDOWS:
        import ctypes
        from ctypes import wintypes
        u, k = ctypes.windll.user32, ctypes.windll.kernel32

        def look(h, _):
            r, pid, name, size = wintypes.RECT(), wintypes.DWORD(), ctypes.create_unicode_buffer(600), wintypes.DWORD(600)
            u.GetWindowRect(h, ctypes.byref(r))
            u.GetWindowThreadProcessId(h, ctypes.byref(pid))
            process = k.OpenProcess(0x1000, False, pid.value)
            k.QueryFullProcessImageNameW(process, 0, name, ctypes.byref(size))
            k.CloseHandle(process)
            if u.IsWindowVisible(h) and name.value.lower().endswith("vesper.exe"):
                found.append((r.left, r.top, r.right - r.left, r.bottom - r.top))
            return True

        u.EnumWindows(ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)(look), 0)
    else:
        found = unplaced()
    return [f for f in found if f[2] < wide and f[3] >= 30]


def unplaced():
    """Linux: (left, top, width, height) of the visible windows that no window manager places (Vesper's own, open menus)."""
    run = lambda *c: subprocess.run(c, capture_output=True, text=True).stdout
    found = []
    for window in re.findall(r"^\s+(0x[0-9a-f]+) ", run("xwininfo", "-root", "-children"), re.M):
        about = run("xwininfo", "-id", window)
        if "Override Redirect State: yes" in about and "IsViewable" in about:
            g = dict(re.findall(r"(Absolute upper-left X|Absolute upper-left Y|Width|Height):\s+(-?\d+)", about))
            box = tuple(int(g[n]) for n in ("Absolute upper-left X", "Absolute upper-left Y", "Width", "Height"))
            if box[2] > 1 and box[3] > 1:
                found.append(box)
    return found


def titled(title):
    """Windows: the handle of the visible window with this title, or None."""
    import ctypes
    u = ctypes.windll.user32
    u.FindWindowW.restype = ctypes.c_void_p
    u.IsWindowVisible.argtypes = [ctypes.c_void_p]
    h = u.FindWindowW(None, title)
    return h if h and u.IsWindowVisible(h) else None


def begins(name, title):
    """An elevated console puts "Administrator:  " before its title, and adds the running command after it."""
    return name.removeprefix("Administrator:").lstrip().startswith(title)


def starting(title):
    """Windows: the handle of a visible window whose title starts so, or None."""
    import ctypes
    from ctypes import wintypes
    u, found, name = ctypes.windll.user32, [], ctypes.create_unicode_buffer(300)

    def look(h, _):
        u.GetWindowTextW(h, name, 300)
        if u.IsWindowVisible(h) and begins(name.value, title):
            found.append(h)
        return True

    u.EnumWindows(ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)(look), 0)
    return found[0] if found else None


def front():
    if not WINDOWS:
        return subprocess.run(["xdotool", "getactivewindow", "getwindowname"], capture_output=True, text=True).stdout.strip()
    import ctypes
    u = ctypes.windll.user32
    u.GetForegroundWindow.restype = ctypes.c_void_p
    u.GetWindowTextW.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_int]
    name = ctypes.create_unicode_buffer(300)
    u.GetWindowTextW(u.GetForegroundWindow(), name, 300)
    return name.value


def app():
    """The program of the window in front, or nothing."""
    if not WINDOWS:
        pid = subprocess.run(["xdotool", "getactivewindow", "getwindowpid"], capture_output=True, text=True).stdout.strip()
        return open("/proc/%s/comm" % pid).read().strip() if pid else ""
    import ctypes
    u = ctypes.windll.user32
    u.GetForegroundWindow.restype = ctypes.c_void_p
    return program(u.GetForegroundWindow())


def program(window):
    """Windows: the file name of the program a window belongs to."""
    import ctypes
    from ctypes import wintypes
    u, k = ctypes.windll.user32, ctypes.windll.kernel32
    k.OpenProcess.restype = ctypes.c_void_p
    u.GetWindowThreadProcessId.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    k.QueryFullProcessImageNameW.argtypes = [ctypes.c_void_p, wintypes.DWORD, ctypes.c_wchar_p, ctypes.c_void_p]
    k.CloseHandle.argtypes = [ctypes.c_void_p]
    pid, size, name = wintypes.DWORD(), wintypes.DWORD(600), ctypes.create_unicode_buffer(600)
    u.GetWindowThreadProcessId(window, ctypes.byref(pid))
    process = k.OpenProcess(0x1000, False, pid.value)
    k.QueryFullProcessImageNameW(process, 0, name, ctypes.byref(size))
    k.CloseHandle(process)
    return os.path.basename(name.value)


def start(args):
    """Windows: Start-Process once stood still for minutes on GitHub's machine, so no shell. Nothing is inherited: whoever
    reads this helper's output must see it end."""
    exe = shutil.which(args[0])
    if not exe:  # Edge is not on the PATH
        import winreg
        exe = winreg.QueryValue(winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\%s.exe" % args[0]).strip('"')
    print(subprocess.Popen([exe, *args[1:]], creationflags=0x00000008 | 0x00000200).pid)  # detached, its own group


def windows():
    import ctypes
    from ctypes import wintypes
    u, name, kind = ctypes.windll.user32, ctypes.create_unicode_buffer(300), ctypes.create_unicode_buffer(300)

    def look(h, _):
        u.GetWindowTextW(h, name, 300)
        if u.IsWindowVisible(h) and name.value:
            u.GetClassNameW(h, kind, 300)
            print("     window %r, class %s, of %s" % (name.value, kind.value, program(h)))
        return True

    sys.stdout.reconfigure(encoding="utf-8")
    u.EnumWindows(ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)(look), 0)


def paging_dialog():
    """GitHub's Windows machine sometimes says that it made a temporary paging file, over the windows of the test. The real
    System Properties has the same title and class, so the words in the box decide."""
    import ctypes
    u, text = ctypes.windll.user32, ctypes.create_unicode_buffer(1000)
    u.FindWindowExW.restype = ctypes.c_void_p
    u.FindWindowExW.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_wchar_p]
    u.SendMessageTimeoutW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p]
    u.PostMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_size_t]
    box = None
    while box := u.FindWindowExW(None, box, "#32770", "System Properties"):
        line = None
        while line := u.FindWindowExW(box, line, "Static", None):
            text.value = ""
            u.SendMessageTimeoutW(line, 0x0D, 1000, text, 2, 2000, None)  # WM_GETTEXT, not waiting for a hung one
            if "temporary paging file" in text.value:
                print("     closed the paging file box of %s" % program(box))
                u.PostMessageW(box, 0x10, 0, 0)  # WM_CLOSE
                time.sleep(1)
                break


def screen_size():
    if WINDOWS:
        import ctypes
        u = ctypes.windll.user32
        u.SetProcessDPIAware()
        return u.GetSystemMetrics(0), u.GetSystemMetrics(1)
    return tuple(int(n) for n in re.search(r"dimensions:\s+(\d+)x(\d+)", subprocess.run(["xdpyinfo"], capture_output=True, text=True).stdout).groups())


def password_window(secret, file=None):
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk
    w = Gtk.Window(title="Sign in")
    e = Gtk.Entry(visibility=False, input_purpose=Gtk.InputPurpose.PASSWORD, text=secret)
    bar, edit, menu, paste = Gtk.MenuBar(), Gtk.MenuItem(label="Edit"), Gtk.Menu(), Gtk.MenuItem(label="Paste")
    paste.connect("activate", lambda _: e.paste_clipboard())
    menu.append(paste)
    edit.set_submenu(menu)
    bar.append(edit)
    if file:
        e.connect("changed", lambda _: open(file, "w").close())
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    box.add(bar)
    box.add(e)
    w.add(box)
    w.set_default_size(400, 80)
    w.show_all()
    w.present()
    e.grab_focus()
    Gtk.main()


def other_window():
    """A plain app that Vesper asks about once. Its History menu holds what no agent may be told."""
    entry = "Vault-5521 statement"
    if WINDOWS:
        import ctypes, tkinter
        w = tkinter.Tk()
        w.title("Other app")
        w.geometry("400x200")
        w.update()
        # Tk draws the items of its own menus itself, so nobody can read their names
        u, handle, text = ctypes.windll.user32, ctypes.c_void_p, ctypes.c_wchar_p
        u.CreateMenu.restype = u.CreatePopupMenu.restype = handle
        u.AppendMenuW.argtypes, u.SetMenu.argtypes = [handle, ctypes.c_uint, handle, text], [handle, handle]
        bar, history = u.CreateMenu(), u.CreatePopupMenu()
        assert u.AppendMenuW(history, 0, 5521, entry) and u.AppendMenuW(bar, 0x10, history, "History")  # 0x10: MF_POPUP
        assert u.SetMenu(int(w.wm_frame(), 16), bar)
        w.mainloop()
    else:
        import gi
        gi.require_version("Gtk", "3.0")
        from gi.repository import Gtk
        w, bar, history, top = Gtk.Window(title="Other app"), Gtk.MenuBar(), Gtk.Menu(), Gtk.MenuItem(label="History")
        history.append(Gtk.MenuItem(label=entry))
        top.set_submenu(history)
        bar.append(top)
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        box.add(bar)
        w.add(box)
        w.set_default_size(400, 200)
        w.connect("destroy", Gtk.main_quit)
        w.show_all()
        Gtk.main()


def button_window(file):
    """Linux: a button that lies over the other windows and leaves a file when it is pressed."""
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk
    w = Gtk.Window(title="Deploy")
    b = Gtk.Button(label="Run")
    b.connect("clicked", lambda _: open(file, "w").close())
    w.add(b)
    w.set_default_size(300, 150)
    w.set_keep_above(True)
    w.show_all()
    w.move(40, 180)
    Gtk.main()


if __name__ == "__main__":
    what, rest = sys.argv[1], sys.argv[2:]
    if what == "raw":
        raw(rest[0], rest[1] if len(rest) > 1 else where())
    elif what == "mcp":
        mcp(*rest)
    elif what == "field":
        try:
            v = json.load(open(rest[0], encoding="utf-8"))[rest[1]]
        except (ValueError, KeyError, OSError):
            v = "no answer"
        print(v if isinstance(v, str) else json.dumps(v, ensure_ascii=False))
    elif what == "where":
        print(where())
    elif what == "listening":
        sys.exit(not listening())
    elif what == "question":
        sys.exit(not question())
    elif what in ("allow", "cancel"):
        answer(what == "allow")
    elif what == "avatar":
        avatar()
    elif what == "say":
        say(rest[0])
    elif what == "type":
        type_words(rest[0])
    elif what == "uid":
        print("runs as", os.getuid())
    elif what == "copyall":
        if WINDOWS:
            import ctypes
            for key, up in ((0x11, 0), (0x41, 0), (0x41, 2), (0x43, 0), (0x43, 2), (0x11, 2), (0x27, 0), (0x27, 2)):
                ctypes.windll.user32.keybd_event(key, 0, up, 0)
                time.sleep(0.05)
        else:
            subprocess.run(["xdotool", "key", "ctrl+a", "ctrl+c", "Right"], check=True)
    elif what == "app":
        print(app())
    elif what == "front":
        sys.stdout.reconfigure(encoding="utf-8")
        print(front())
    elif what == "window":
        if WINDOWS:
            sys.exit(not titled(rest[0]))
        sys.exit(subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^%s$" % rest[0]], capture_output=True).returncode)
    elif what == "raise":
        import ctypes
        from ctypes import wintypes
        u, h, r = ctypes.windll.user32, titled(rest[0]) or starting(rest[0]), wintypes.RECT()
        if not h:
            sys.exit(1)
        if begins(front(), rest[0]):
            sys.exit(0)
        u.SetProcessDPIAware()
        u.GetWindowRect.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
        u.GetWindowRect(h, ctypes.byref(r))
        click((r.left + r.right) // 2, r.top + 12)
        time.sleep(0.3)
        if not begins(front(), rest[0]):  # something lay over the title: Windows lets who has just pressed a key move the keyboard
            for up in (0, 2):
                u.keybd_event(0x12, 0, up, 0)
            u.SetForegroundWindow.argtypes = [ctypes.c_void_p]
            u.SetForegroundWindow(h)
            time.sleep(0.3)
        sys.exit(not begins(front(), rest[0]))
    elif what == "menus":
        if WINDOWS:
            import ctypes
            u = ctypes.windll.user32
            u.FindWindowW.restype = ctypes.c_void_p
            u.IsWindowVisible.argtypes = [ctypes.c_void_p]
            h = u.FindWindowW("#32768", None)
            print(int(bool(h and u.IsWindowVisible(h))))
        else:
            print(len(unplaced()))
    elif what == "escape":
        import ctypes
        for up in (0, 2):
            ctypes.windll.user32.keybd_event(27, 0, up, 0)
    elif what == "menu":
        import ctypes
        for key, up in ((0x12, 0), (0x46, 0), (0x46, 2), (0x12, 2)):
            ctypes.windll.user32.keybd_event(key, 0, up, 0)
    elif what == "yellow":
        if rest == ["vesper"]:  # the middle of each: at the edges a window is see-through
            own = vesper_windows()
            print(max(yellow(x + w // 4, y + h // 4, w // 2, h // 2) for x, y, w, h in own) if len(own) > 1 else "windows found: %d" % len(own))
        elif rest:
            q = question()
            print(yellow(*q[:4]) if q else 1000)
        else:
            print(yellow(0, 0, *screen_size()))
    elif what == "button-window":
        button_window(rest[0])
    elif what == "start":
        start(rest)
    elif what == "windows":
        windows()
    elif what == "paging-dialog":
        paging_dialog()
    elif what == "other-window":
        other_window()
    elif what == "password-window":
        password_window(*rest)
