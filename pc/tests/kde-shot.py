# A picture of all monitors from KWin: python3 kde-shot.py <file.jpg>
import os, sys, threading
from gi.repository import Gio, GLib
from PIL import Image

r, w = os.pipe()
fds = Gio.UnixFDList.new(); fds.append(w); os.close(w)
data = bytearray()
def drain():
    while piece := os.read(r, 1 << 20):
        data.extend(piece)
reader = threading.Thread(target=drain, daemon=True); reader.start()
got, _ = Gio.bus_get_sync(Gio.BusType.SESSION).call_with_unix_fd_list_sync("org.kde.KWin", "/org/kde/KWin/ScreenShot2", "org.kde.KWin.ScreenShot2", "CaptureWorkspace",
    GLib.Variant("(a{sv}h)", ({"include-cursor": GLib.Variant("b", True)}, 0)), None, 0, 20000, fds, None)
fds = None  # the last end that is open for writing, or the reader waits for more
reader.join(10)
about = got.unpack()[0]
Image.frombuffer("RGB", (about["width"], about["height"]), bytes(data), "raw", "BGRX", about["stride"], 1).save(sys.argv[1], quality=80)
