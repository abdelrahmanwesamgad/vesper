#!/bin/bash
# X11 with two keyboards, the second one on: bash tests/desktop.sh bash tests/keys.sh <vesper> <folder>
V=$1; OUT=$2; BAD=0; mkdir -p "$OUT"; exec 2>&1
T=${VESPER_TRIAL:-$V} # `do`, `step` and `picture` past the running app: a build with --features trial
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; BAD=1; fi; }
second() { python3 -c '
import ctypes, sys
x = ctypes.CDLL("libX11.so.6"); x.XOpenDisplay.restype = ctypes.c_void_p
d = ctypes.c_void_p(x.XOpenDisplay(None)); state = (ctypes.c_ubyte * 64)()
x.XkbLockGroup(d, 0x100, 1); x.XSync(d, 0); x.XkbGetState(d, 0x100, state); sys.exit(state[0] != 1)'; }
got() { rm -f "$OUT/keys.txt"; xterm -e sh -c "stty raw -echo; cat > '$OUT/keys.txt'" & sleep 2; "$T" step "$@"; sleep 0.7; pkill -x xterm; sleep 0.4; cat -v "$OUT/keys.txt"; echo; }
SHORTCUTS=('{"kind":"key","text":"ctrl+a"}' '{"kind":"key","text":"ctrl+z"}' '{"kind":"key","text":"ctrl+q"}' '{"kind":"key","text":"ctrl+w"}')
SIGNS='!#$%&()*+,-./09:;<=>?@AZ[]^_`az{|}~ bcdefghijklmnop'
for pair in us,fr us,de us,ara ara,us; do
  setxkbmap -layout "$pair"; sleep 0.3
  check "$pair: the second keyboard is on" second
  got "{\"kind\":\"type\",\"text\":\"$SIGNS\"}"
  check "$pair: types every sign" '[ "$(cat "$OUT/keys.txt")" = "$SIGNS" ]'
  got "${SHORTCUTS[@]}" # directly after a long text: the keys that were borrowed for it are free again
  check "$pair: shortcuts are the right ones" '[ "$(cat -v "$OUT/keys.txt")" = "^A^Z^Q^W" ]'
done
setxkbmap us; exit $BAD
