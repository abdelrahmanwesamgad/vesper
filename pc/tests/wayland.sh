#!/bin/bash
# What works in a Wayland session, on GNOME's own window manager without a monitor: bash tests/wayland.sh <vesper> <folder>
cd "$(dirname "$0")" || exit 1
if [ -z "${VESPER_INSIDE:-}" ]; then
  export VESPER_INSIDE=1 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME LANG=C.UTF-8 LIBGL_ALWAYS_SOFTWARE=1
  export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-$(mktemp -d)}
  unset DISPLAY WAYLAND_DISPLAY
  exec dbus-run-session -- mutter --headless --wayland --virtual-monitor 1280x800 -- bash "$(pwd)/wayland.sh" "$@"
fi
V=$1; OUT=$2; mkdir -p "$OUT"; BAD=0
T=${VESPER_TRIAL:-$V} # `do`, `step` and `picture` past the running app: a build with --features trial
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; BAD=1; fi; }
export XDG_DATA_HOME=$OUT/data; mkdir -p "$XDG_DATA_HOME/vesper"
echo '{"ai":"web","web_address":"http://127.0.0.1:8766/v1","web_model":"fake"}' > "$XDG_DATA_HOME/vesper/settings.json"
gsettings set org.gnome.desktop.interface toolkit-accessibility true
python3 fake_ai.py 8766 Calculator > "$OUT/ai.txt" 2>&1 & AI=$!
python3 person.py > "$OUT/person.txt" 2>&1 & KEYS=$!
for _ in $(seq 100); do curl -s -o /dev/null http://127.0.0.1:8766/ && break; sleep 0.2; done
echo "display ${DISPLAY:-none}, wayland ${WAYLAND_DISPLAY:-none}"
"$T" do "open the calculator" > "$OUT/open.txt" 2>&1
check "says what does not work here" 'grep -q "This is a Wayland session" "$OUT/open.txt"'
sleep 3
"$T" screen > "$OUT/screen.txt" 2>&1
check "opens an app and reads its window" 'grep -q "Button \"7\"" "$OUT/screen.txt"'
"$T" do "press seven" > "$OUT/press.txt" 2>&1; sleep 1
"$T" screen > "$OUT/after.txt" 2>&1
check "presses a button in it" 'grep -q "Pressed" "$OUT/press.txt" && ! cmp -s "$OUT/screen.txt" "$OUT/after.txt" && grep -qE "(TextArea|TextField|StaticText)[^\"]*\"7" "$OUT/after.txt"'
"$T" step '{"kind":"key","text":"ctrl+n"}' > "$OUT/key.txt" 2>&1
check "says that it cannot press keys" 'grep -q "lets no program press keys" "$OUT/key.txt"'
"$V" > "$OUT/app.txt" 2>&1 & APP=$!
sleep 6
check "the app itself starts and stays open" 'kill -0 $APP && grep -q "ready after" "$XDG_DATA_HOME/vesper/vesper.log"'
head -c 1500 "$OUT/open.txt"; head -20 "$OUT/screen.txt"; cat "$OUT/press.txt"; head -8 "$OUT/after.txt"; cat "$OUT/key.txt" "$XDG_DATA_HOME/vesper/vesper.log"
kill $APP $AI $KEYS 2>/dev/null; pkill -f gnome-calculator
exit $BAD
