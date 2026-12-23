#!/bin/bash
# Starts Vesper with scripted plans and uses it like a person. Only for GitHub's Macs, see app.swift.
[ "$GITHUB_ACTIONS" = true ] || { echo "only for GitHub's Macs"; exit 2; }
cd "$(dirname "$0")" || exit 1
swiftc -swift-version 5 app.swift -o "$RUNNER_TEMP/app" || exit 1
export VESPER_CODEX=$PWD/fake-codex
export FAKE_PLANS='[[{"kind":"click","at":"Pay now"}],[{"kind":"click","at":"Delete account"}],[{"kind":"highlight","at":"Button Bold","text":"Press this"}],
  [{"kind":"open_url","text":"http://127.0.0.1:8931/fast"},{"kind":"again"}],[{"kind":"click","at":"Button of fast"}],
  [{"kind":"open_url","text":"http://127.0.0.1:8931/slow"},{"kind":"again"}],[{"kind":"click","at":"Button of slow"}]]'
python3 - <<'PAGES' &
import http.server, time
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        p = self.path[1:]
        if p == "slow": time.sleep(2)
        self.send_response(200); self.send_header("Content-Type", "text/html"); self.end_headers()
        self.wfile.write(("<title>t</title><button onclick=\"o.textContent='pressed %s'\">Button of %s</button><p id=o>nothing yet</p>" % (p, p)).encode())
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(("127.0.0.1", 8931), H).serve_forever()
PAGES
server=$!
open -a Safari "$PWD/page.html"
/Applications/Vesper.app/Contents/MacOS/Vesper & vesper=$! # not `open`: this way it has the shell's Accessibility
sample $vesper 12 -file "$RUNNER_TEMP/start.txt" >/dev/null 2>&1 & # what a slow start is busy with
"$RUNNER_TEMP/app"; code=$?
tail -20 ~/Library/Logs/Vesper.log
screencapture -x "$RUNNER_TEMP/app.png"
sed -n "/Call graph/,/Total number/p" "$RUNNER_TEMP/start.txt" | grep -A45 "main-thread" | cut -c1-170
kill $vesper $server
exit $code
