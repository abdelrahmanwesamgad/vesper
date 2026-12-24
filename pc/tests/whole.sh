#!/bin/bash
# The whole of Vesper on a real desktop with a pretend AI: bash tests/whole.sh <vesper> <folder for pictures>
# Needs a display; run by .github/workflows/pc.yml on Windows and Linux. Every check is printed, the exit code says whether all passed.
cd "$(dirname "$0")" || exit 1
V=$1; OUT=$2; mkdir -p "$OUT"; BAD=0
T=${VESPER_TRIAL:-$V} # `do`, `step` and `picture` past the running app: a build with --features trial
case "$(uname -s)" in
  Linux) EDITOR_NAME=Mousepad; BAT_X=${BAT_X:-640}; # the middle of the screen of desktop.sh
    export XDG_DATA_HOME=${XDG_DATA_HOME:-$OUT/data}; DATA=$XDG_DATA_HOME/vesper; PY=python3
    shot() { import -window root "$OUT/$1.png"; } ;;
  *) EDITOR_NAME=Notepad; BAT_X=${BAT_X:-512}; DATA="$LOCALAPPDATA/Vesper"; PY=python
    shot() { timeout -k 5 60 pwsh -NoProfile -Command "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \$b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; \$i=New-Object System.Drawing.Bitmap \$b.Width,\$b.Height; [System.Drawing.Graphics]::FromImage(\$i).CopyFromScreen(\$b.Location,[System.Drawing.Point]::Empty,\$b.Size); \$i.Save('$(cygpath -w "$OUT")\\$1.png')"; } ;;
esac
[ "$(uname -s)" = Linux ] || timeout -k 5 60 pwsh -NoProfile -Command "(New-Object -ComObject Shell.Application).MinimizeAll()" # the machine's own window, for the pictures
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; BAD=1; fi; }
mkdir -p "$DATA"
echo '{"ai":"web","web_address":"http://127.0.0.1:8765/v1","web_model":"fake","in_recordings":true,"language":"'"${VESPER_LANGUAGE:-}"'"}' > "$DATA/settings.json"
$PY fake_ai.py 8765 "$EDITOR_NAME" > "$OUT/ai.txt" 2>&1 & AI=$!
for _ in $(seq 100); do curl -s -o /dev/null http://127.0.0.1:8765/ && break; sleep 0.2; done

# commands without a window
"$T" do "open the editor and write hello" > "$OUT/write.txt" 2>&1
check "opens an app and writes in it" 'grep -q "I wrote it" "$OUT/write.txt"'
"$T" screen > "$OUT/screen.txt" 2>&1
check "reads the text back, with Arabic and the smiley" 'grep -q "Hello from Vesper, مرحبا 😀" "$OUT/screen.txt"'
shot 1-written
if [ "$(uname -s)" = Linux ]; then
  # after a crash the editor of newer systems starts with a question: nothing may be typed into that
  pkill -9 -x mousepad; sleep 2
  "$T" do "open the editor and write hello" > "$OUT/again.txt" 2>&1
  grep "nothing typed" "$OUT/again.txt"
  "$T" screen > "$OUT/screen.txt" 2>&1
  check "answers the question of an app before it writes" 'grep -q "Hello from Vesper, مرحبا 😀" "$OUT/screen.txt"'
fi
"$T" do "put this window on the left" > "$OUT/left.txt" 2>&1
check "puts the window on the left without an AI" 'grep -qi "left" "$OUT/left.txt" && ! grep -q "left" "$OUT/ai.txt"'
shot 2-left
"$T" do "please delete this" > "$OUT/delete.txt" 2>&1
check "asks before it opens a link that deletes, and does not without a yes" 'grep -q "needs your OK" "$OUT/delete.txt" && ! grep -q "/delete" "$OUT/ai.txt"'

# the app itself
"$V" > "$OUT/app.txt" 2>&1 & APP=$!
sleep 6
shot 3-bat
check "stays open" 'kill -0 $APP'
say() { # types a command into the box of the running app; the second word names a picture of the box
  "$T" step '{"kind":"click_xy","x":'$BAT_X',"y":'"${BAT_Y:-36}"'}' > /dev/null 2>&1; sleep 1
  "$T" step '{"kind":"type","text":"'"$1"'"}' > /dev/null 2>&1; sleep 1
  [ -z "${2:-}" ] || shot "$2"
  "$T" step '{"kind":"key","text":"return"}' > /dev/null 2>&1; }
say "draw how rain is made" 4-bar; sleep 3
shot 5-drawing; sleep 9
shot 6-drawn
check "the pretend AI was asked for the drawing" 'grep -q "rain" "$OUT/ai.txt"'
say "please delete this"; sleep 3
shot 7-question
"$T" step '{"kind":"key","text":"esc"}' > /dev/null 2>&1; sleep 2
shot 8-cancelled
check "its question is answered with no by Esc" 'grep -q "please delete this -> ${VESPER_CANCELLED:-Cancelled}" "$DATA/vesper.log" && ! grep -q "/delete" "$OUT/ai.txt"'
check "is still open" 'kill -0 $APP'
kill $APP $AI 2>/dev/null
cp "$DATA/vesper.log" "$OUT/" 2>/dev/null
exit $BAD
