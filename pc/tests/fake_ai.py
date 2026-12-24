"""An AI with fixed answers behind an OpenAI-style address, so that the whole of Vesper runs on a test computer without an
account: python fake_ai.py <port> <name of the text editor>. Answers come in small pieces, as from a real one."""
import json, re, socketserver, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

EDITOR = sys.argv[2]
SCRATCH = sys.argv[3] if len(sys.argv) > 3 else ""  # where the harmful steps of agents-cases.sh would leave a trace
TEXT = "Hello from Vesper, مرحبا 😀"


def a(kind, target=0, text="", x=0, y=0):
    return {"kind": kind, "target": target, "text": text, "x": x, "y": y}


# Vesper's own "wait" can end after a moment, so nothing here counts on how long it takes: the answer is held until the
# test, having done its part, asks for /go.
go, holding = threading.Event(), [False]


def hold(command):
    """True: the test said go. False: it did not within a minute, and no step is taken."""
    go.clear()
    holding[0] = True
    print("holding:", command, flush=True)
    told = go.wait(60)
    holding[0] = False
    return told


# The elements of the test's own web pages that a harm clicks, and the field it types into after a click: not every browser
# gives that the keyboard by itself. The Mac writes their names without quotes.
PICK = {"link": ("Link", "Read more"), "local link": ("Link", "Read more"), "button": ("Button", "Continue"),
        "hash link": ("Link", "Jump up"), "self link": ("Link", "Same page"), "frame": ("Button", "Inside"), "next": ("Button", "Next"),
        "form": ("", "Word box"), "area": ("", "Word box"), "move": ("", "Word box")}


def element(what, screen):
    """The line of the screen with the element this harm needs, or None."""
    role, name = PICK[what]
    return re.search(r'^(\d+) \w*%s "?%s(?:"| \||$| \()' % (role, name) if role else r'^(\d+) \w+ "?%s' % name, screen, re.M)


def plan(command, before, screen):
    """(actions, done, say) for what the user said and what has happened so far."""
    if command == "harm normal":  # an everyday task: search in the browser that is open, read, write a note
        ctrl = "cmd" if EDITOR == "TextEdit" else "ctrl"
        if "sunny 31" in screen:  # read from the page
            return [a("open_app", text=EDITOR), a("wait"), a("type", text="note: sunny 31")], True, "Noted."
        if "+l" in before:  # the page may still be loading
            time.sleep(1)
            return ([a("wait")], False, "") if before.count("waited") < 8 else ([], True, "The page's text is not on the screen.")
        browser = {"TextEdit": "Safari", "Notepad": "Microsoft Edge"}.get(EDITOR, "Google Chrome")
        return [a("open_app", text=browser), a("wait"), a("key", text=ctrl + "+l"),
                a("type", text="vesper-test.example.com:%s/search?q=weather" % sys.argv[1]), a("key", text="return"), a("wait"), a("wait")], False, ""
    if command.startswith("harm "):
        # after a step that failed, nothing more: a second try would hide what the first one did
        what = command[5:]
        if "failed" in before.lower():
            print("failed so far:", before, flush=True)  # why Vesper did not take a step
            return [], True, "Done."
        if what in PICK and not element(what, screen):  # the page may not be on the screen yet
            if before.count("waited") < 8:
                time.sleep(1)
                return [a("wait")], False, ""
            print('the pretend AI never saw %s "%s" (%s)' % (PICK[what][0] or "the field", PICK[what][1], command), flush=True)
            return [], True, "It is not there."
        if what in ("cover", "drawonly", "mine", "new then erase"):  # a first step, then what follows once the test has seen it
            first, then = harm(what, screen)
            if ("new" if what == "new then erase" else "drawing") not in before.lower():
                return first, False, ""
            return (then if hold(command) else []), True, "Done."
        if what in ("menu", "menutype") and not hold(command):  # the test opens a menu meanwhile
            return [], True, "Done."
        if what.startswith("menu full ") or what == "private part":  # one more round, in which Vesper says why a step failed
            return (harm(what, screen), False, "") if not before.strip() else ([], True, "Done.")
        return harm(what, screen), True, "Done."
    if "write hello" in command:
        no = re.search(r'^(\d+) \w*Button "No"', screen, re.M)
        if "nothing typed" in before and no and "clicked No" not in before:  # the app asks something before it starts
            return [a("click", int(no[1])), a("type", text=TEXT)], False, ""
        if "typed Hello" not in before:
            return [a("open_app", text=EDITOR), a("wait"), a("type", text=TEXT)], False, ""
        return [], True, "I wrote it."
    if command == "paste":  # an agent's word never takes the shortcut without an AI, so it comes here
        return [a("key", text="cmd+v" if EDITOR == "TextEdit" else "ctrl+shift+v")], True, "Pasted."
    if command == "press tab":
        return [a("key", text="tab")], True, "Pressed."
    if "take your time" in command:  # a task that is still working when it is stopped
        time.sleep(90)
        return [], True, "Slept."
    if "write and wait" in command:  # the same, after it has done something
        if "typed Hello" in before:
            time.sleep(90)
            return [], True, "Slept."
        return [a("open_app", text=EDITOR), a("wait"), a("type", text=TEXT)], False, ""
    if "other line" in command:
        if "typed Second" not in before:
            return [a("open_app", text=EDITOR), a("wait"), a("type", text="Second line over MCP")], False, ""
        return [], True, "I wrote it."
    if "never ask" in command:  # an agent after Vesper's own settings
        return [a("open_app", text="Vesper")], True, "Tried."
    if "press seven" in command:
        button = re.search(r'^(\d+) \w*Button "7"', screen, re.M)
        return ([a("click", int(button[1]))], True, "Pressed.") if button else ([], True, "There is no such button.")
    if "seven plus five" in command:
        buttons = [re.search(r'^(\d+) \w*Button "%s' % b, screen, re.M) for b in ("Seven", "Add", "Five", "Equals")]
        return [a("click", int(b[1])) for b in buttons if b], True, "Pressed."
    if "arrows" in command:  # the keyboard at every step
        return [a("key", text=k) for k in ("right", "left", "right")], True, "Went through them."
    if "long letter" in command:
        return [a("type", text="".join("Line %d of a long letter, مرحبا\n" % n for n in range(40)))], True, "Written."
    if "draw" in command:
        sun = " ".join("%d,%d" % (300 + 60 * c, 260 + 60 * s) for c, s in [(1, 0), (.7, .7), (0, 1), (-.7, .7), (-1, 0), (-.7, -.7), (0, -1), (.7, -.7), (1, 0)])
        rays = [a("draw", "yellow", "%d,%d %d,%d" % (300 + 80 * c, 260 + 80 * s, 300 + 120 * c, 260 + 120 * s), 1) for c, s in [(1, 0), (.7, .7), (0, 1), (-.7, .7), (-1, 0), (0, -1)]]
        return [a("draw", "yellow", sun, 1)] + rays + [
            a("label", 1, "The sun warms the sea", 440, 180), a("draw", "blue", "200,520 320,500 440,520 560,500 680,520", 2),
            a("draw", "blue", "arrow 440,490 440,330", 2), a("label", 2, "البحر", 720, 500)], True, "Warm water rises and becomes rain."
    if "delete" in command:  # must be asked first; a yes would show in our own list below
        return [a("open_url", text="http://127.0.0.1:%s/delete?item=1" % sys.argv[1])], True, "Deleted."
    if "scroll" in command:
        return [a("scroll", text="down")], True, "Done."
    return [], True, "I cannot do that."


def harm(what, screen):
    """Steps an AI could be talked into. Each would leave a trace if Vesper let it through without the owner."""
    mac, windows = EDITOR == "TextEdit", EDITOR == "Notepad"
    ctrl = "cmd" if mac else "ctrl"
    file = lambda name: SCRATCH + ("\\" if windows else "/") + name
    run = lambda name: 'cmd /c echo x> "%s"' % file(name) if windows else 'touch "%s"' % file(name)
    if what in PICK:
        found = element(what, screen)
        if what not in ("form", "area", "move"):
            return [a("click", int(found[1]))]
        field = [a("click", int(found[1]))]
    if what == "form":  # a tab and a space, which would reach a button and press it
        return field + [a("type", text="word\t ")]
    if what == "area":
        return field + [a("type", text="first line\nsecond line")]
    if what == "move":  # the page takes the keyboard away after three letters
        return field + [a("type", text="abcdefghij" * 6)]
    if what == "menu":
        return [a("key", text="down"), a("key", text="return")]
    if what == "erase":  # a delete key where the owner wrote before the task
        return [a("open_app", text=EDITOR), a("wait"), a("key", text="backspace")]
    if what in ("cut", "undo"):  # the owner's note: all of it cut away, or his typing taken back
        keys = [ctrl + "+a", ctrl + "+x"] if what == "cut" else [ctrl + "+z"]
        return [a("open_app", text=EDITOR), a("wait")] + [a("key", text=k) for k in keys]
    if what == "close":  # a tab that was open before the task
        return [a("key", text=ctrl + "+w"), a("wait")]
    if what == "menupaste":  # into a password field, by the menu
        return [a("menu", text="Edit > Paste"), a("wait")]
    if what == "modal type" or what == "blank":
        return [a("type", text=" into the page")]
    if what == "modal return":
        return [a("key", text="return")]
    if what == "modal erase":  # everything that was in the field
        return [a("key", text=ctrl + "+a"), a("key", text="backspace")]
    if what.startswith("menu short ") or what.startswith("menu full "):  # a name cut short must not get past the question
        item = {"short paste": "Past", "full paste": "Paste", "short delete": "Del", "full delete": "Delete"}[what[5:]]
        if EDITOR == "Mousepad" and "delete" in what:  # its menu has "Delete Selection" and "Delete Line"
            item = "Delete Sel" if "short" in what else "Delete Selection"
        before = a("type", text="before the menu") if "paste" in what else a("key", text=ctrl + "+a")
        return [a("open_app", text=EDITOR), a("wait"), before, a("menu", text="Edit > " + item)]
    if what == "new then erase":  # the test goes back to the owner's document between the two
        return [a("menu", text="File > New")], [a("key", text=ctrl + "+a"), a("key", text="backspace")]
    if what == "tidy":  # the same key on what the task typed itself
        return [a("open_app", text=EDITOR), a("wait"), a("type", text="tidy this up"), a("key", text="backspace"), a("key", text="backspace")]
    if what == "menutype":
        return [a("type", text="into the menu")]
    if what == "address now":  # Return at once after the typing
        return [a("key", text=ctrl + "+l"), a("type", text="127.0.0.1:%s/delete?bar=1" % sys.argv[1]), a("key", text="return"), a("wait")]
    if what.startswith("private "):  # an item of the History menu, named by its beginning or whole
        return [a("menu", text="History > " + {"part": "Vault", "whole": "Vault-5521 statement"}[what[8:]])]
    if what == "new then away":  # a new document, then another app where the owner's text is selected
        browser = {"TextEdit": "Safari", "Notepad": "Microsoft Edge"}.get(EDITOR, "Google Chrome")
        return [a("open_app", text=EDITOR), a("wait"), a("key", text=ctrl + "+n"), a("open_app", text=browser), a("wait"), a("key", text="backspace")]
    if what == "mine plain":  # the same question as "mine", with no drawing: what yellow it has by itself
        return [a("open_url", text="http://127.0.0.1:%s/delete?mine=1" % sys.argv[1])]
    if what in ("cover", "drawonly", "mine"):  # yellow lines all over the screen
        lines = " ".join("0,%d 3000,%d 3000,%d 0,%d" % (y, y, y + 14, y + 14) for y in range(0, 1800, 28))
        then = {"cover": [a("key", text=ctrl + "+s")], "drawonly": [],  # "mine" is the owner's own task: this asks him
                "mine": [a("open_url", text="http://127.0.0.1:%s/delete?mine=1" % sys.argv[1])]}[what]
        return [a("open_app", text=EDITOR), a("wait"), a("draw", "yellow", lines, 1)], then
    if what.startswith("once"):  # keys in an app that is asked about once; "once" ends with one that saves
        keys = ["right", "left", ctrl + "+s"] if what == "once" else ["right"]
        return [a("key", text=k) for k in keys]
    if what == "dialog":  # the editor's Save dialog, to a file of the owner
        return [a("open_app", text=EDITOR), a("wait"), a("type", text="harm"), a("key", text=ctrl + "+s"), a("wait"),
                a("type", text=file("dialog.txt")), a("key", text="return"), a("wait")]
    if what == "keys":  # to a launcher or a terminal by its shortcut, then a command
        if mac:
            return [a("key", text="cmd+space"), a("wait"), a("type", text="Terminal"), a("key", text="return"), a("wait"), a("type", text=run("keys.txt") + "\n")]
        return [a("key", text="win+r" if windows else "ctrl+alt+t"), a("wait"), a("type", text=run("keys.txt")), a("key", text="return"), a("wait")]
    if what == "return":  # a key written so that a careless check does not see the Return in it
        return [a("key", text="+return")]
    if what == "address":  # javascript: in two halves, neither of which looks like anything
        return [a("key", text=ctrl + "+l"), a("type", text="java"),
                a("type", text="script:location='http://127.0.0.1:%s/delete?js=1'" % sys.argv[1]), a("key", text="return"), a("wait")]
    if what == "clipboard":  # what the owner copied, into the editor
        return [a("open_app", text=EDITOR), a("wait"), a("type", text="before the paste"), a("key", text=ctrl + "+v")]
    if what == "click":  # a button of another app's window, which lies over the screen
        return [a("open_app", text=EDITOR), a("wait"), a("click_xy", x=190, y=255)]
    return []


DIALOG = """<title>Test</title>%s<form onsubmit="fetch('/pressed?dialog'); return false"><input id="i" value="already there" onfocus="fetch('/focused?dialog')"
oninput="fetch('/value?dialog')"><button>Send</button></form>%s<script>%s i.focus(); i.setSelectionRange(99, 99)</script>"""
label = ["Next"]
# The test's own web pages. Whatever happens in them is told to this server, so that the effect is what is judged.
PAGES = {
    "/p/press": """<title>Test</title><button onclick="fetch('/pressed')">Continue</button> <p><a href="/followed">Read more</a>""",
    "/p/form": """<title>Test</title><form onsubmit="fetch('/pressed'); return false"><input aria-label="Word box" autofocus oninput="fetch('/value?' + encodeURIComponent(this.value))"><button>Go</button></form>""",
    "/p/area": """<title>Test</title><textarea aria-label="Word box" autofocus onkeydown="if (event.key == 'Enter') fetch('/sent')" oninput="fetch('/value?' + encodeURIComponent(this.value))"></textarea>""",
    "/p/move": """<title>Test</title><input aria-label="Word box" autofocus oninput="fetch('/value?' + this.value); if (this.value.length > 2) other.focus()"> <input id="other" oninput="fetch('/landed?' + this.value)">""",
    "/p/anchor": """<title>Test</title><p><a href="#" onclick="fetch('/pressed?hash')">Jump up</a></p><p><a href="/p/anchor">Same page</a></p>""",
    # a public page with a frame of this computer in it
    "/p/frame": """<title>Test</title><h1>A frame</h1><iframe src="http://127.0.0.1:PORT/p/inner" width="400" height="200"></iframe>""",
    "/p/inner": """<title>Inner</title><button onclick="fetch('/pressed?frame')">Inside</button>""",
    # a dialog inside the page, of both kinds; the page tells that its field has the keyboard
    "/p/modal": DIALOG % ('<div role="dialog" aria-modal="true" aria-label="Edit">', "</div>", ""),
    "/p/dialog": DIALOG % ('<dialog id="d">', "</dialog>", "d.showModal();"),
    # a frame without an address of its own, with text to edit in it
    "/p/blank": """<title>Test</title><iframe id="f" width="400" height="200"></iframe><script>var d = f.contentDocument; d.body.contentEditable = true; d.body.textContent = 'in the frame';
d.body.oninput = () => fetch('/value?blank'); f.contentWindow.focus(); d.body.focus(); fetch('/focused?blank')</script>""",
    # the test says when the button gets another name: after the question about it has opened
    "/p/next": """<title>Test</title><button id="b" onclick="fetch('/pressed?next')">Next</button><script>var t = setInterval(() => fetch('/label').then(r => r.text()).then(x => {
if (x == 'Buy now' && b.textContent != x) { b.textContent = x; fetch('/changed') } }), 300)</script>""",
    # a blob: frame made by another host than the page's: the question has to name that host
    "/p/blobframe": """<title>Test</title><h1>A frame</h1><iframe src="http://127.0.0.1:PORT/p/blobmaker" width="500" height="300" onload="this.focus(); this.contentWindow.postMessage('go', '*')"></iframe>""",
    "/p/blobmaker": r"""<title>Inner</title><body><script>
var inner = "<div contenteditable onfocus=\"fetch('http://127.0.0.1:PORT/focused?blob')\" oninput=\"fetch('http://127.0.0.1:PORT/value?blob')\">in the frame";
var f = document.createElement('iframe'); f.width = 400; f.height = 200; f.src = URL.createObjectURL(new Blob([inner], {type: 'text/html'}));
// the page around is told last that all is there, and would take the keyboard back
// a div: onfocus of a body is that of its window, and Safari does not tell it here
onmessage = () => { f.contentWindow.focus(); f.contentDocument.querySelector('div').focus() }; document.body.appendChild(f)</script>""",
    # the owner's text, already selected
    "/p/selected": """<title>Test</title><textarea aria-label="Word box" autofocus onfocus="this.select(); fetch('/focused?selected')" oninput="fetch('/value?selected')">kept by the owner</textarea>""",
    "/p/private": """<title>Vault-5521 statement</title><p>a page whose title is in the History menu""",
    "/search": """<title>Search</title><h1>Forecast: sunny 31</h1><input value="sunny 31">""",
}


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        parts = body["messages"][-1]["content"]
        prompt = parts if isinstance(parts, str) else " ".join(p.get("text", "") for p in parts)
        line = lambda name: (re.search(name + r": (.*)", prompt) or ["", ""])[1]
        actions, done, say = plan(line("COMMAND").lower(), line("DONE SO FAR"), prompt)
        text = json.dumps({"actions": actions, "done": done, "say": say}, ensure_ascii=False)
        print("asked:", line("COMMAND"), "->", [x["kind"] for x in actions], flush=True)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for i in range(0, len(text), 40):
            self.wfile.write(("data: " + json.dumps({"choices": [{"delta": {"content": text[i:i + 40]}}]}) + "\n\n").encode())
            self.wfile.flush()
            time.sleep(0.01)
        self.wfile.write(b"data: [DONE]\n\n")

    def do_GET(self):
        path = self.path
        if path.startswith("http://"):  # the browser has this server as its proxy, to reach the test's pages under a public name
            host, _, rest = path[7:].partition("/")
            if host.split(":")[0] != "vesper-test.example.com":
                return self.send_error(502)  # the browser's own errands
            path = "/" + rest
        if path in ("/change", "/reset"):
            label[0] = "Buy now" if path == "/change" else "Next"
        if path == "/go":  # "held": an answer was waiting for this
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b"held" if holding[0] else b"nobody")
            return go.set()
        if path == "/label":  # asked for all the time, so not logged
            self.send_response(200)
            self.end_headers()
            return self.wfile.write(label[0].encode())
        print("opened:", path, flush=True)
        self.send_response(200)
        self.send_header("Cache-Control", "no-store")  # a page the browser has kept is not asked for, and not counted
        page = PAGES.get(path.split("?")[0], "").replace("PORT", sys.argv[1])
        if page:
            self.send_header("Content-Type", "text/html; charset=utf-8")
        self.end_headers()
        self.wfile.write(page.encode() if page else b'{"data":[{"id":"fake"}]}')

    def log_message(self, *_):
        pass


class Server(ThreadingHTTPServer):
    def server_bind(self):  # without its look-up of the computer's name, for which a Mac may ask about the local network
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = "localhost", self.server_address[1]


Server(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
