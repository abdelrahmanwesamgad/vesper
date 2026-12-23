#!/bin/bash
# The other AIs, with stand-ins for their programs: no account needed, nothing is clicked. tests/ai.sh [Vesper program]
app=${1:-/Applications/Vesper.app/Contents/MacOS/Vesper}
D=$(mktemp -d); bad=0; mkdir "$D/bin"; echo "COMMAND: open Safari" > "$D/prompt"
cat > "$D/bin/claude" <<'PY'
#!/usr/bin/python3
import json, os, sys
me, mode = os.path.basename(sys.argv[0]), os.environ.get("MODE", "")
out = lambda m: print(json.dumps(m), flush=True)
args = " ".join(sys.argv)
if me == "agy": out({"event": "init", "init": {"agent": "" if mode == "noagent" else "vesper"}})
for line in sys.stdin:
    plan = '{"actions":[{"kind":"open_app","target":0,"text":"Safari","x":0,"y":0}],"done":true,"say":"ok"}'
    if me == "claude":
        locked = "--tools  --strict-mcp-config --setting-sources  --disable" in args
        out({"type": "system", "subtype": "init", "tools": [] if locked else ["Bash"]})
        if mode == "tool": out({"type": "stream_event", "event": {"content_block": {"type": "tool_use"}}})
        if mode == "out": out({"type": "result", "is_error": True, "result": "Not logged in"}); continue
        out({"type": "stream_event", "event": {"delta": {"type": "text_delta", "text": plan}}}); out({"type": "result", "result": plan})
    else:
        if mode == "tool" or '"command(*)"' not in args or "tools: []" not in open(".agents/agents/vesper.md").read():
            out({"event": "step_update", "step_update": {"step_type": "tool", "tool_name": "run_command"}})
        if mode == "out": print("Error: authentication required", flush=True); sys.exit(1)
        out({"event": "step_update", "step_update": {"step_type": "agent_response", "text_delta": plan}}); out({"event": "result", "result": {"status": "SUCCESS"}})
PY
chmod +x "$D/bin/claude"; cp "$D/bin/claude" "$D/bin/agy"
cat > "$D/web.py" <<'PY'
import http.server, json
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path.startswith("/key"): return self.reply(401, '{"error":{"message":"Incorrect API key"}}')
        if self.path.startswith("/simple") and "response_format" in body: return self.reply(400, '{"error":{"message":"unknown field response_format"}}')
        words = ['Sure:\n```json\n{"actions":[{"kind":"open_app","te', 'xt":"Safari"}],', '"done":true,"say":"ok"}\n```']
        self.reply(200, "".join("data: " + json.dumps({"choices": [{"delta": {"content": w}}]}) + "\n\n" for w in words) + "data: [DONE]\n\n")
    def reply(self, code, text):
        self.send_response(code); self.end_headers(); self.wfile.write(text.encode())
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(("127.0.0.1", 8932), H).serve_forever()
PY
python3 "$D/web.py" & server=$!
try() { # try <name> <expected> <AI> <mode or address> [model] [twice]
  got=$(env PATH="$D/bin:$PATH" VESPER_AI="$3" MODE="$4" VESPER_AI_URL="$4" VESPER_MODEL="${5-m}" "$app" --plan "$D/prompt" $6 2>&1 | tr "\n" " ")
  [ "$6" ] && [ "$(grep -o "open_app 0 Safari" <<<"$got" | wc -l)" -ne 2 ] && got="only one step: $got" && set -- "$1" "two steps"
  case "$got" in *"$2"*) echo "ok    $1";; *) echo "WRONG $1: $got"; touch "$D/bad";; esac
}
try "Claude plans" "open_app 0 Safari" claude "" &
try "Claude starts a tool" "tried to use a tool" claude tool &
try "Claude is signed out" "not signed in" claude out &
try "a second step with Claude" "open_app 0 Safari" claude "" m twice &
try "Antigravity plans" "open_app 0 Safari" antigravity "" &
try "Antigravity starts a tool" "tried to use a tool" antigravity tool &
try "Antigravity without the tool-free agent" "cannot run without tools" antigravity noagent &
try "Antigravity is signed out" "not signed in" antigravity out &
try "a web AI plans" "open_app 0 Safari" web http://127.0.0.1:8932/v1 &
try "a web AI that knows no answer format" "open_app 0 Safari" web http://127.0.0.1:8932/simple &
try "a wrong key" "key is missing or wrong" web http://127.0.0.1:8932/key &
try "nothing at the address" "nothing answers" web http://127.0.0.1:9/v1 &
for j in $(jobs -p); do [ "$j" = $server ] || wait "$j"; done
kill $server; wait $server 2>/dev/null; [ ! -e "$D/bad" ]; code=$?; rm -rf "$D"; exit $code
