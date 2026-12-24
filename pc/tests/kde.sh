#!/bin/bash
# The same on KDE: Plasma's window manager and panel without a monitor, its portal, and a person who says no once and then yes.
# bash tests/kde.sh <vesper> <folder> [scaled|two]: on a monitor with the scale 1.5, or on two of them
cd "$(dirname "$0")" || exit 1
if [ -z "${VESPER_INSIDE:-}" ]; then
  export VESPER_INSIDE=1 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE KDE_FULL_SESSION=true KDE_SESSION_VERSION=6 XDG_MENU_PREFIX=plasma- LANG=C.UTF-8 LIBGL_ALWAYS_SOFTWARE=1 KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1
  XDG_CONFIG_HOME=$(mktemp -d); XDG_CACHE_HOME=$(mktemp -d); XDG_DATA_HOME=$(mktemp -d); export XDG_CONFIG_HOME XDG_CACHE_HOME XDG_DATA_HOME
  export MONITORS=$3 SIZE="--width 1280 --height 800"; mkdir -p "$2"
  [ "$3" = scaled ] && SIZE="--width 1920 --height 1200"; [ "$3" = two ] && SIZE="$SIZE --output-count 2"
  printf '[Layout]\nUse=true\nLayoutList=us,ara,de\n' > "$XDG_CONFIG_HOME/kxkbrc"
  unset DISPLAY WAYLAND_DISPLAY CI # with CI set KWin wants a graphics card
  login() { XDG_RUNTIME_DIR=$(mktemp -d) dbus-run-session -- bash -c 'pipewire > /dev/null 2>&1 & wireplumber > /dev/null 2>&1 & sleep 1
    # a scale that is new in a session does not reach all of the X server: this session only sets it
    [ "$MONITORS" = scaled ] && kwin_wayland --virtual $SIZE --no-lockscreen --exit-with-session "kscreen-doctor output.1.scale.1.5" 2> /dev/null
    exec kwin_wayland --virtual --xwayland $SIZE --no-lockscreen --exit-with-session "bash $0 $1 $2" 2> "$2/kwin.txt"' "$(pwd)/kde.sh" "$@"; }
  login "$@"; BAD=$?
  LATER=1 login "$@" || BAD=1
  exit $BAD
fi
exec 2>&1
V=$1; OUT=$2; BAD=0; DATA=$XDG_DATA_HOME/vesper; mkdir -p "$DATA" "$XDG_DATA_HOME/applications" ~/Pictures # KDE takes no picture without that folder
T=${VESPER_TRIAL:-$V} # `do`, `step` and `picture` past the running app: a build with --features trial
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; BAD=1; fi; }
sed "s|^Exec=.*|Exec=$V|" ../package/vesper.desktop > "$XDG_DATA_HOME/applications/vesper.desktop"
echo '{"ai":"web","web_address":"http://127.0.0.1:8765/v1","web_model":"none","never_ask":true}' > "$DATA/settings.json"
dbus-update-activation-environment --all
pkill -f xdg-desktop-portal # KWin has started it before there was a screen, without half of what it can do
kbuildsycoca6 > /dev/null 2>&1
plasmashell > "$OUT/plasmashell.txt" 2>&1 &
python3 fake_ai.py 8765 KWrite > "$OUT/ai.txt" 2>&1 &
sleep 8; (kscreen-doctor -o; xprop -root RESOURCE_MANAGER _NET_WORKAREA) > "$OUT/monitors.txt" 2>&1
SEEN=0
look() { SEEN=$((SEEN + 1)); echo "$SEEN: $*" >> "$OUT/look.txt"; python3 kde-shot.py "$OUT/seen-$SEEN.jpg" >> "$OUT/look.txt" 2>&1; } # a picture for the person who reads the results
step() { echo "$ $*" >> "$OUT/steps.txt"; "$T" step "$@" >> "$OUT/steps.txt" 2>&1; look "$@"; }
screen() { "$T" screen > "$OUT/$1.txt" 2>&1; }
# These do not know KWin's clipboard protocol and open a window that takes the focus for a moment. About 1 of 30 times Qt 6.10
# then does not notice that its window has the focus again, and drops every key until the next such moment.
steady() { for _ in $(seq 10); do sleep 0.3; python3 kde-focus.py > /dev/null 2>&1 && return; command wl-paste -l > /dev/null 2>&1; done; }
wl-copy() { command wl-copy "$@"; steady; }
wl-paste() { command wl-paste "$@"; local code=$?; steady; return $code; }
kwin() { gdbus call --session -d org.kde.KWin -o "$1" -m "org.kde.$2" "${@:3}" 2>&1; }
window() { kwin /KWin KWin.getWindowInfo "$(kwin /WindowsRunner krunner1.Match "$1" | grep -oE "\{[0-9a-f-]{36}\}" | head -1)"; } # what KWin says about it
same_panel() { # the start button and the open apps, left in the panel, look alike in both pictures
  python3 -c '
import sys
from PIL import Image, ImageChops, ImageStat
a, b = (i.convert("L").crop((0, i.height * 15 // 16, i.height * 2 // 5, i.height)) for i in map(Image.open, sys.argv[1:]))
sys.exit(ImageStat.Stat(ImageChops.difference(a, b)).mean[0] > 15)' "$@"
}
RETURN='{"kind":"key","text":"return"}'; WAIT='{"kind":"wait"}'
tell() { step '{"kind":"click_xy","x":640,"y":36}'; sleep 1; step "{\"kind\":\"type\",\"text\":\"$1\"}"; step "$RETURN"; sleep "$2"; } # the way people use it: a click on the bat, and a typed command

printf 'x' > "$OUT/note.txt"; kwrite "$OUT/note.txt" > "$OUT/kwrite.txt" 2>&1 & sleep 5 # it was there before Vesper
if [ -n "${LATER:-}" ]; then
  python3 person.py "$OUT/talk" > "$OUT/person-later.txt" 2>&1 &
  "$T" step '{"kind":"key","text":"ctrl+a"}' '{"kind":"type","text":"after a new login"}' '{"kind":"key","text":"ctrl+s"}' > "$OUT/later.txt" 2>&1; sleep 2
  check "after a new login it works without a question" '[ "$(cat "$OUT/note.txt")" = "after a new login" ] && ! grep "presses" "$OUT/person-later.txt"'
  cat "$OUT/later.txt" "$OUT/person-later.txt"; kill $(jobs -p) 2> /dev/null; pkill -x kwrite
  exit $BAD
fi
"$T" step '{"kind":"key","text":"escape"}' > "$OUT/asks.txt" 2>&1
check "tells which button to press" 'grep -q "Press “Approve”" "$OUT/asks.txt"'
touch "$OUT/talk.no"; python3 person.py "$OUT/talk" > "$OUT/person.txt" 2>&1 &
"$T" do "go through the arrows" > "$OUT/no.txt" 2>&1
check "a no is said in words, and there is no second question in the same command" 'grep -q "the answer was no" "$OUT/no.txt" && [ "$(grep -c "presses Deny" "$OUT/person.txt")" = 1 ]'
rm "$OUT/talk.no"
"$V" > "$OUT/app.txt" 2>&1 & APP=$!
for _ in $(seq 60); do [ -s "$DATA/permission" ] && break; sleep 0.5; done
check "the desktop asks again, and the yes is kept" '[ -s "$DATA/permission" ]'
for _ in $(seq 40); do grep -q "the desktop has the shortcut" "$DATA/vesper.log" && break; sleep 0.5; done; look start
step '{"kind":"key","text":"ctrl+alt+space"}'; sleep 3
check "the shortcut to talk works" 'grep -q "voice session on\|No microphone was found" "$DATA/vesper.log"'
grep -q "voice session on" "$DATA/vesper.log" && step '{"kind":"key","text":"ctrl+alt+space"}'

printf 'what was there' | wl-copy
look kwrite; screen editor
check "knows the editor in front" 'grep -q "^front app: KWrite" "$OUT/editor.txt"'
step '{"kind":"key","text":"ctrl+a"}' '{"kind":"type","text":"Hello, World! (2 + 2 = 4)\nsecond line\n\nمرحبا بالعالم 😀 é"}'; sleep 1
step '{"kind":"key","text":"ctrl+s"}'; sleep 2; cp "$OUT/note.txt" "$OUT/note-1.txt"
check "shortcuts work, and English, Arabic, a smiley and several lines come into an editor" '[ "$(cat "$OUT/note-1.txt")" = "$(printf "Hello, World! (2 + 2 = 4)\nsecond line\n\nمرحبا بالعالم 😀 é")" ]'
wl-paste -n > "$OUT/clip-1.txt" 2>&1
check "gives the clipboard back" '[ "$(cat "$OUT/clip-1.txt")" = "what was there" ]'
step '{"kind":"key","text":"ctrl+a"}' '{"kind":"key","text":"ctrl+c"}'; sleep 1; wl-paste -n > "$OUT/clip-2.txt" 2>&1
check "copies with ctrl+a and ctrl+c" 'grep -qx "second line" "$OUT/clip-2.txt" && grep -qxF "مرحبا بالعالم 😀 é" "$OUT/clip-2.txt"'
kwin /Layouts KeyboardLayouts.setLayout 1 > "$OUT/layout.txt"
step '{"kind":"key","text":"ctrl+a"}' '{"kind":"type","text":"English, while Arabic is on"}'; step '{"kind":"key","text":"ctrl+s"}'; sleep 2; cp "$OUT/note.txt" "$OUT/note-2.txt"
kwin /Layouts KeyboardLayouts.getLayout >> "$OUT/layout.txt"; kwin /Layouts KeyboardLayouts.setLayout 0 >> "$OUT/layout.txt"
check "shortcuts and English text work while an Arabic keyboard is on" '[ "$(cat "$OUT/note-2.txt")" = "English, while Arabic is on" ] && grep -q "uint32 1" "$OUT/layout.txt"'
kwin /Layouts KeyboardLayouts.setLayout 2 > /dev/null
step '{"kind":"key","text":"ctrl+a"}' '{"kind":"type","text":"a ^ b, `c` < d"}'; step '{"kind":"key","text":"ctrl+s"}'; sleep 2; cp "$OUT/note.txt" "$OUT/note-3.txt"
kwin /Layouts KeyboardLayouts.getLayout > "$OUT/german.txt"; kwin /Layouts KeyboardLayouts.setLayout 0 > /dev/null
check "a sign that a German keyboard does not have leaves that keyboard on" 'grep -qxF "a ^ b, \`c\` < d" "$OUT/note-3.txt" && grep -q "uint32 2" "$OUT/german.txt"'
# Qt shows nobody the menu of a text field: Vesper knows that it does not know, and goes by the steps of the task
menu_is() { step "{\"kind\":\"key\",\"text\":\"$1\"}"; sleep 1; "$T" menu > "$OUT/menu.txt" 2>&1; echo "after $1: $(cat "$OUT/menu.txt")" >> "$OUT/look.txt"; grep -qx "menu open: $2" "$OUT/menu.txt"; }
check "never takes an open menu for a closed one" 'menu_is shift+f10 "nothing tells" && menu_is esc "nothing tells"'
printf 'what was there' | wl-copy
konsole -e bash -c "cat > '$OUT/typed.txt'" > "$OUT/konsole.txt" 2>&1 & sleep 5; look konsole
screen terminal
step '{"kind":"type","text":"Hello, World! (2 + 2 = 4)\nsecond line"}' "$RETURN" '{"kind":"scroll","text":"down"}' "$RETURN" '{"kind":"type","text":"مرحبا بالعالم 😀 é"}' "$RETURN" "$WAIT" '{"kind":"key","text":"ctrl+shift+v"}' "$RETURN" "$WAIT"
step '{"kind":"key","text":"ctrl+d"}'; sleep 1
check "types into the terminal" 'grep -qxF "Hello, World! (2 + 2 = 4)" "$OUT/typed.txt" && grep -qx "second line" "$OUT/typed.txt" && grep -qxF "مرحبا بالعالم 😀 é" "$OUT/typed.txt"'
check "scrolls" 'grep -q $(printf "\033")"\[6~" "$OUT/typed.txt"'
check "gives the clipboard back after the terminal" 'grep -qxF "what was there" "$OUT/typed.txt"'

step '{"kind":"open_app","text":"KCalc"}'; sleep 3; look; screen calc
check "opens an app, and knows that it is in front" 'grep -q "^front app: KCalc" "$OUT/calc.txt"'
check "reads its buttons" 'grep -qE "Button \"Seven\"" "$OUT/calc.txt"'
"$T" do "seven plus five" > "$OUT/sum.txt" 2>&1; sleep 1; look; screen sum-after
check "presses buttons: 7 + 5 = 12" 'grep -qE "\"12\"" "$OUT/sum-after.txt"'
step '{"kind":"window","text":"maximize"}'; sleep 1; window KCalc > "$OUT/max.txt"
check "makes a window as large as the screen" 'grep -q ".maximizeHorizontal.: <[^>]*[1-3]>" "$OUT/max.txt" && grep -q ".maximizeVertical.: <[^>]*[1-3]>" "$OUT/max.txt"'
step '{"kind":"window","text":"maximize"}'; sleep 1; window KCalc > "$OUT/max2.txt"
check "and leaves it so when asked again" '[ -s "$OUT/max.txt" ] && cmp -s "$OUT/max.txt" "$OUT/max2.txt"'
screen large
AT=$(sed -nE 's/.*Button "Nine" \(([0-9]+),([0-9]+)\).*/"x":\1,"y":\2/p' "$OUT/large.txt" | head -1)
check "knows the places in it" '[ -n "$AT" ]'
[ -n "$AT" ] && step "{\"kind\":\"click_xy\",$AT}"; sleep 1; screen clicked
check "clicks at a place" '[ "$(grep -c "\"9\"" "$OUT/clicked.txt")" -gt "$(grep -c "\"9\"" "$OUT/large.txt")" ]'
step '{"kind":"window","text":"left"}'; sleep 1; window KCalc > "$OUT/left.txt"
step '{"kind":"window","text":"right"}'; sleep 1; window KCalc > "$OUT/right.txt"
check "puts a window on the left" 'grep -q ".width.: <640.0>.* .x.: <0.0>" "$OUT/left.txt"'
check "puts a window on the right" 'grep -q ".width.: <640.0>.* .x.: <640.0>" "$OUT/right.txt"'
if [ "$MONITORS" = two ]; then
  step '{"kind":"key","text":"super+shift+right"}'; sleep 1; window KCalc > "$OUT/other.txt"; screen second
  AT=$(sed -nE 's/.*Button "Eight" \(([0-9]+),([0-9]+)\).*/"x":\1,"y":\2/p' "$OUT/second.txt" | head -1)
  [ -n "$AT" ] && step "{\"kind\":\"click_xy\",$AT}"; sleep 1; screen clicked2
  check "clicks on the second monitor" 'grep -qE ".x.: <(1[3-9]|2)[0-9]+.0>" "$OUT/other.txt" && grep -q "TextField \"98\"" "$OUT/clicked2.txt"'
  step '{"kind":"key","text":"super+shift+left"}'; sleep 1
fi
step '{"kind":"window","text":"minimize"}'; sleep 1; window KCalc > "$OUT/min.txt"
check "makes a window small" 'grep -q ".minimized.: <true>" "$OUT/min.txt"'
step '{"kind":"open_app","text":"KCalc"}'; sleep 2; screen raised
kwin /WindowsRunner krunner1.Match KCalc > "$OUT/windows.txt"
check "brings an app that is open to the front, not a second one" 'grep -q "^front app: KCalc" "$OUT/raised.txt" && [ "$(pgrep -cx kcalc)" = 1 ]'
step '{"kind":"open_app","text":"KWrite"}'; sleep 2; screen raised2
check "and another one" 'grep -q "^front app: KWrite" "$OUT/raised2.txt" && [ "$(pgrep -cx kwrite)" = 1 ]'
"$T" picture "$OUT/picture.jpg" > "$OUT/picture.txt" 2>&1
check "takes a picture of the screen" 'file -b "$OUT/picture.jpg" | grep -q 1280x800 && same_panel "$OUT/picture.jpg" "$OUT/seen-$SEEN.jpg"'
"$T" picture "$OUT/again.jpg" >> "$OUT/picture.txt" 2>&1
check "leaves no file behind" '! ls ~/Pictures/*.png ~/*.png 2> /dev/null'
printf '[General]\ncount=1\nrules=1\n\n[1]\nDescription=no keyboard for it\nwmclass=kcalc\nwmclassmatch=2\nacceptfocus=false\nacceptfocusrule=2\n' > "$XDG_CONFIG_HOME/kwinrulesrc"; kwin /KWin KWin.reconfigure > /dev/null; sleep 1
"$T" step '{"kind":"open_app","text":"KCalc"}' > "$OUT/behind.txt" 2>&1; look behind
check "says so when an app does not come to the front" 'grep -q "KCalc did not come to the front" "$OUT/behind.txt"'
pkill -x kcalc; rm "$XDG_CONFIG_HOME/kwinrulesrc"; kwin /KWin KWin.reconfigure > /dev/null; sleep 1

# with a pretend AI
check "the app itself stays open" 'kill -0 $APP'
step '{"kind":"key","text":"ctrl+a"}' '{"kind":"key","text":"delete"}'
tell "write hello" 5; tell "write hello" 5
step '{"kind":"key","text":"ctrl+s"}'; sleep 2; cp "$OUT/note.txt" "$OUT/note-3.txt"
check "writes Arabic and a smiley where nothing is selected, and nothing else" '[ "$(cat "$OUT/note-3.txt")" = "Hello from Vesper, مرحبا 😀Hello from Vesper, مرحبا 😀" ]'
step '{"kind":"key","text":"ctrl+a"}'
step '{"kind":"click_xy","x":640,"y":36}'; sleep 1
step '{"kind":"type","text":"draw how rain is made"}'; PLAIN=$OUT/seen-$SEEN.jpg; step "$RETURN"; sleep 10; look drawing
check "draws after a click on the bat and a typed command" 'grep -q "draw how rain is made" "$OUT/ai.txt" && grep -q "Warm water rises" "$DATA/vesper.log"'
check "the panel stays visible" 'same_panel "$PLAIN" "$OUT/seen-$SEEN.jpg"'
step '{"kind":"click_xy","x":300,"y":400}'; step '{"kind":"type","text":"through the drawing"}'; sleep 1; screen through
check "clicks go through the drawing" 'grep -q "through the drawing" "$OUT/through.txt"'

# what lies on the clipboard survives a long text that has to go through it
konsole -e bash -c "cat > '$OUT/letter.txt'" >> "$OUT/konsole.txt" 2>&1 & sleep 5
letter() { : > "$OUT/letter.txt"; tell "write a long letter" 6; [ "$(grep -c "long letter, مرحبا" "$OUT/letter.txt")" -ge 39 ]; }
same() { wl-paste -l >> "$OUT/kinds.txt" 2>&1; wl-paste -n --type "$1" 2>> "$OUT/kinds.txt" | cmp - "$2" >> "$OUT/kinds.txt" 2>&1; }
python3 -c '
import os, sys
from PIL import Image
i = Image.frombytes("RGB", (1280, 800), os.urandom(3 * 1280 * 800))
i.save(sys.argv[1] + "/copied.png"); i.save(sys.argv[1] + "/copied.jpg")' "$OUT"
printf 'file://%s/note.txt\r\nfile:///etc/hostname\r\n' "$OUT" > "$OUT/copied.uri"; printf 'from an app that is closed' > "$OUT/copied.txt"
wl-copy --type image/png < "$OUT/copied.png"; sleep 1
check "a copied picture survives a long text" 'letter && same image/png "$OUT/copied.png"'
wl-copy --type text/uri-list < "$OUT/copied.uri"; sleep 1
check "copied files survive a long text" 'letter && same text/uri-list "$OUT/copied.uri"'
wl-copy < "$OUT/copied.txt"; sleep 1; pkill -x wl-copy; sleep 1
check "what an app had copied that is closed survives a long text" 'letter && same text/plain "$OUT/copied.txt"'
wl-copy < "$OUT/copied.txt"; sleep 1; pkill -STOP -x wl-copy
check "types nothing over what an app holds that hangs" '! letter && [ ! -s "$OUT/letter.txt" ]'; sleep 9; pkill -CONT -x wl-copy; sleep 1
check "and says so" 'same text/plain "$OUT/copied.txt" && grep -q "write a long letter -> .*cannot be saved" "$DATA/vesper.log"'
kill $APP; sleep 1; wl-copy --type image/jpeg < "$OUT/copied.jpg"
"$V" >> "$OUT/app.txt" 2>&1 & APP=$!; sleep 9
check "what was copied before the start survives too, whatever kind it is" 'letter && same image/jpeg "$OUT/copied.jpg"'

TRAY=$(gdbus call --session -d org.kde.StatusNotifierWatcher -o /StatusNotifierWatcher -m org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierWatcher RegisteredStatusNotifierItems | grep -oE ":[0-9]+\.[0-9]+" | head -1)
gdbus call --session -d "$TRAY" -o /MenuBar -m com.canonical.dbusmenu.Event 1 clicked "<0>" 0 > "$OUT/tray.txt" 2>&1; sleep 2 # "End" in the menu of KDE's icon for it
tell "go through the arrows" 4; look ended
check "says so when it is ended in the tray" 'grep -q "go through the arrows -> .*took the keyboard and the mouse away" "$DATA/vesper.log"'
sleep 18; tell "go through the arrows" 5
check "and a later command works again" 'grep -q "go through the arrows -> Went through them" "$DATA/vesper.log"'
kill $APP; sleep 1
check "the desktop asked only once for each" '[ "$(grep -c "presses Approve" "$OUT/person.txt")" = 1 ] && [ "$(grep -c "presses OK" "$OUT/person.txt")" = 1 ] && [ "$(grep -c "presses Allow" "$OUT/person.txt")" = 1 ]'
for f in monitors asks no person look steps ai app picture editor note-1 clip-1 clip-2 note-2 layout terminal typed calc sum sum-after max max2 large clicked left right other second clicked2 min raised raised2 windows behind note-3 through kinds tray; do echo "=== $f"; head -c 3500 "$OUT/$f.txt" 2> /dev/null; echo; done
echo "=== log"; cat "$DATA/vesper.log"; echo "=== kwin"; tail -n 60 "$OUT/kwin.txt"
kill $(jobs -p) 2> /dev/null; pkill -x "kcalc|kwrite|konsole"
exit $BAD
