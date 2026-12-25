#!/bin/bash
# Keys, clicks and windows in a Wayland session: GNOME without a monitor, its portal, and a person who says yes once.
# bash tests/portal.sh <vesper> <folder>; SIZE=2560x1600 SCALE=2 for an enlarged screen
cd "$(dirname "$0")" || exit 1
if [ -z "${VESPER_INSIDE:-}" ]; then
  export VESPER_INSIDE=1 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME LANG=C.UTF-8 LIBGL_ALWAYS_SOFTWARE=1
  XDG_RUNTIME_DIR=$(mktemp -d); XDG_CONFIG_HOME=$(mktemp -d); export XDG_RUNTIME_DIR XDG_CONFIG_HOME
  unset DISPLAY WAYLAND_DISPLAY
  exec dbus-run-session -- bash "$(pwd)/portal.sh" "$@"
fi
V=$1; OUT=$2; mkdir -p "$OUT"; BAD=0
T=${VESPER_TRIAL:-$V} # `do`, `step` and `picture` past the running app: a build with --features trial
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; BAD=1; fi; }
export XDG_DATA_HOME=$OUT/data; DATA=$XDG_DATA_HOME/vesper; mkdir -p "$DATA"
mkdir -p "$XDG_DATA_HOME/applications"; sed "s|^Exec=.*|Exec=$V|" ../package/vesper.desktop > "$XDG_DATA_HOME/applications/vesper.desktop"
echo '{"ai":"web","web_address":"http://127.0.0.1:9/v1","web_model":"none","never_ask":true}' > "$DATA/settings.json"
pipewire > /dev/null 2>&1 & wireplumber > /dev/null 2>&1 & sleep 1
[[ "${SCALE:-1}" != *.* ]] || gsettings set org.gnome.mutter experimental-features "['scale-monitor-framebuffer']"
gnome-shell --headless --wayland --unsafe-mode --virtual-monitor "${SIZE:-1280x800}" > "$OUT/shell.txt" 2>&1 &
for _ in $(seq 60); do [ -S "$XDG_RUNTIME_DIR/wayland-0" ] && break; sleep 0.5; done; sleep 4
XAUTHORITY=$(ls "$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth.* | head -1); export XAUTHORITY WAYLAND_DISPLAY=wayland-0 DISPLAY=:0
dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY XAUTHORITY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE XDG_RUNTIME_DIR XDG_DATA_HOME LIBGL_ALWAYS_SOFTWARE
gsettings set org.gnome.desktop.interface toolkit-accessibility true
[ -z "${SCALE:-}" ] || python3 scale.py "$SCALE"
/usr/libexec/gsd-xsettings > /dev/null 2>&1 & # tells X11 apps, and so Vesper, how much is enlarged
python3 person.py "$OUT/talk" > "$OUT/person.txt" 2>&1 &
portals() { PORTALS=; for p in xdg-desktop-portal-gtk xdg-desktop-portal-gnome xdg-desktop-portal; do /usr/libexec/$p --replace -v >> "$OUT/$p.txt" 2>&1 & PORTALS+=" $!"; sleep 1; done; }
gone() { for p in $PORTALS; do grep -q "CoreDumping:.0" "/proc/$p/status" 2> /dev/null || return 0; done; return 1; }
portals
SEEN=0
look() { # a picture for the person who reads the results
  SEEN=$((SEEN + 1))
  gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell/Screenshot -m org.gnome.Shell.Screenshot.Screenshot false false "$OUT/seen-$SEEN.png" > /dev/null 2>> "$OUT/look.txt"
  echo "$SEEN: the pointer is at $(gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval 'global.get_pointer()' 2>&1)" >> "$OUT/look.txt"
}
end_it() { # what GNOME does when the screen is locked
  for f in inhibit uninhibit; do gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval "global.backend.get_remote_access_controller().${f}_remote_access()" >> "$OUT/look.txt" 2>&1; done
}
dbus-monitor --session "interface='org.gnome.Mutter.RemoteDesktop.Session'" "type='error'" > "$OUT/bus.txt" 2>&1 &
step() { echo "$ $*" >> "$OUT/steps.txt"; "$T" step "$@" >> "$OUT/steps.txt" 2>&1; look; }
start() { "$V" >> "$OUT/app.txt" 2>&1 & APP=$!; }
logged() { for _ in $(seq 60); do grep -q "$1" "$DATA/vesper.log" && break; sleep 0.5; done; }

GLOBAL=$(grep -l GlobalShortcuts /usr/share/xdg-desktop-portal/portals/*.portal)
touch "$OUT/talk.no" # the person closes the question about the shortcut
start; for _ in $(seq 60); do [ -s "$DATA/permission" ] && break; sleep 0.5; done
check "the desktop asks, and the yes is kept" '[ -s "$DATA/permission" ]'
if [ -n "$GLOBAL" ]; then
  logged "no shortcut"; rm "$OUT/talk.no"
  kill $APP; sleep 0.5; start; sleep 5; kill $APP; sleep 0.5
  check "asks for the shortcut only once after a no" 'grep -q "no shortcut" "$DATA/vesper.log" && ! grep -q "has the shortcut" "$DATA/vesper.log"'
  sed -i 's/"no_shortcut": *"[^"]*"/"no_shortcut":""/' "$DATA/settings.json" # as if chosen in the menu
  start; logged "has the shortcut"
fi
sleep 1
"$T" step '{"kind":"key","text":"esc"}' # GNOME starts with its overview, where such shortcuts do not count
if [ -n "$GLOBAL" ]; then look
  # without a microphone Vesper says so instead
  touch "$OUT/talk"; for _ in $(seq 20); do grep -q "voice session on\|No microphone was found" "$DATA/vesper.log" && break; sleep 0.5; done; look
  check "the shortcut to talk works" 'grep -q "voice session on\|No microphone was found" "$DATA/vesper.log"'
  if grep -q "voice session on" "$DATA/vesper.log"; then
    touch "$OUT/talk"; for _ in $(seq 20); do grep -q "voice session off" "$DATA/vesper.log" && break; sleep 0.5; done
    check "the same shortcut ends it" 'grep -q "voice session off" "$DATA/vesper.log"'
  fi
fi
look
check "the app itself stays open" 'kill -0 $APP'
kill $APP; sleep 0.5
printf 'what was there' | xclip -selection clipboard -i
foot sh -c "cat > '$OUT/typed.txt'" 2> "$OUT/foot.txt" & sleep 4
RETURN='{"kind":"key","text":"return"}'; PASTE='{"kind":"key","text":"ctrl+shift+v"}'; WAIT='{"kind":"wait"}'
# an app that takes its time to hand over what was copied
pkill -STOP xclip; while sleep 0.25; do pkill -CONT xclip; sleep 0.05; pkill -STOP xclip; done & SLOW=$!
step '{"kind":"type","text":"Hello, World! (2 + 2 = 4)\nsecond line"}' "$RETURN" '{"kind":"scroll","text":"down"}' "$RETURN"
kill $SLOW; pkill -CONT xclip
"$T" screen > "$OUT/unread.txt" 2>&1
check "says so when it cannot read the app in front" 'grep -qx "front app: an app that cannot be read" "$OUT/unread.txt"'
step '{"kind":"type","text":"مرحبا بالعالم، هذا نص أطول من قطعة واحدة 😀 é"}' "$RETURN" "$WAIT" "$WAIT" "$PASTE" "$RETURN" "$WAIT"
step '{"kind":"key","text":"ctrl+d"}'
sleep 1
check "types into an app that it cannot read" 'grep -qxF "Hello, World! (2 + 2 = 4)" "$OUT/typed.txt" && grep -qx "second line" "$OUT/typed.txt"'
check "scrolls" 'grep -q $(printf "\033")"\[6~" "$OUT/typed.txt"'
check "types letters that the keyboard does not have" 'grep -qxF "مرحبا بالعالم، هذا نص أطول من قطعة واحدة 😀 é" "$OUT/typed.txt"'
check "gives the clipboard back" 'grep -qxF "what was there" "$OUT/typed.txt"'
foot sh -c "cat > '$OUT/frozen.txt'" 2>> "$OUT/foot.txt" & sleep 3
printf 'from an app that froze' | xclip -selection clipboard -i; sleep 0.5; pkill -STOP xclip
"$T" step '{"kind":"type","text":"one line\nand another"}' > "$OUT/kept.txt" 2>&1; pkill -CONT xclip; look
check "types nothing when the clipboard cannot be saved" 'grep -q "I typed nothing" "$OUT/kept.txt" && [ ! -s "$OUT/frozen.txt" ]'
sleep 2; check "the desktop's own services do not crash over that" '! gone'
pkill foot; sleep 1
foot sh -c "cat > '$OUT/long.txt'" 2>> "$OUT/foot.txt" & sleep 3
LETTERS=$(printf 'Typed letter by letter, until somebody says stop. %.0s' 1 2 3 4 5 6 7 8)
for text in x "$LETTERS"; do FROM=$(date +%s%N); "$T" step "{\"kind\":\"type\",\"text\":\"$text\"}" >> "$OUT/steps.txt" 2>&1; echo "${#text} letters in $((($(date +%s%N) - FROM) / 1000000)) ms" >> "$OUT/look.txt"; done
"$T" step "{\"kind\":\"type\",\"text\":\"$LETTERS$LETTERS$LETTERS$LETTERS$LETTERS$LETTERS$LETTERS$LETTERS\"}" > "$OUT/ended.txt" 2>&1 & TYPES=$!
sleep 1.5; end_it; wait $TYPES; look
check "stops when the desktop takes the keyboard away" 'grep -q "took the keyboard and the mouse away" "$OUT/ended.txt"'
# GNOME's portal falls over a key that is on its way while it ends the permission; until the next login the one above it then
# gives nobody the clipboard
if gone; then echo "note: GNOME's portal has crashed"; portals; fi
pkill foot; sleep 1
# the first ones are those that were cut off; without free_shift shift stays down: "LS", and no line break
foot sh -c "cat > '$OUT/capitals.txt'" 2>> "$OUT/foot.txt" & sleep 3
python3 cut-off.py; "$T" step '{"kind":"type","text":"A: B|C ls"}' "$RETURN" >> "$OUT/steps.txt" 2>&1; sleep 1; pkill foot; sleep 1
check "types capitals after programs were cut off in the middle of one" 'grep -qxE "A+: B[|]C ls" "$OUT/capitals.txt"'
xterm & sleep 3; "$T" screen > "$OUT/older.txt" 2>&1
check "knows an X11 app by its name" 'grep -qix "front app: xterm" "$OUT/older.txt"'
step '{"kind":"key","text":"ctrl+d"}'; sleep 1
step '{"kind":"open_app","text":"Calculator"}'; sleep 4
step '{"kind":"window","text":"maximize"}'; sleep 1
"$T" screen > "$OUT/large.txt" 2>&1
check "knows the places in a window that fills the screen" 'grep -qE "Button \"7\" \([0-9]+,[0-9]+\)" "$OUT/large.txt"'
AT=$(sed -nE 's/.*Button "7" \(([0-9]+),([0-9]+)\).*/"x":\1,"y":\2/p' "$OUT/large.txt" | head -1)
step "{\"kind\":\"click_xy\",$AT}"; sleep 1
"$T" screen > "$OUT/clicked.txt" 2>&1
check "clicks at a place" 'grep -qE "(TextArea|TextField|StaticText)[^\"]*\"7" "$OUT/clicked.txt"'
step '{"kind":"window","text":"left"}'; sleep 1
"$T" screen > "$OUT/left.txt" 2>&1
check "puts a window on the left, and claims no places then" 'grep -q "Button \"7\"" "$OUT/left.txt" && ! grep -q "Button \"7\" (" "$OUT/left.txt"'
step '{"kind":"open_app","text":"Text Editor"}'; sleep 4
step '{"kind":"type","text":"مرحبا 😀 é"}'; sleep 1
"$T" screen > "$OUT/editor.txt" 2>&1
check "opens an app that the desktop starts, and writes Arabic and a smiley" 'grep -q "^front app: Text Editor" "$OUT/editor.txt" && grep -q "مرحبا 😀 é" "$OUT/editor.txt"'
# only the app tells of its menus here, and only GTK 4 is believed when it shows none. The menu of the text is not among what it
# shows: then nothing may be told ("nothing tells", so an agent's step asks), but never that there is none
menu_is() { step "{\"kind\":\"key\",\"text\":\"$1\"}"; sleep 1; "$T" menu > "$OUT/menu.txt" 2>&1; echo "after $1: $(cat "$OUT/menu.txt")" >> "$OUT/look.txt"; grep -qxE "menu open: ($2)" "$OUT/menu.txt"; }
check "no menu is open, and it says so" 'menu_is esc false'
check "does not say that no menu is open while the one of the text is" 'menu_is shift+f10 "true|nothing tells"'
check "that one is closed" 'menu_is esc false'
check "sees the open menu of the window" 'menu_is f10 true && menu_is esc false'
# after F10 the keyboard stays on the menu's button, where nothing is typed; a new tab has it in its text
step '{"kind":"key","text":"ctrl+t"}'; sleep 1
windows() { gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval "global.display.list_all_windows().filter(w => w.window_type == 0).length"; }
WINDOWS=$(windows)
step '{"kind":"open_app","text":"Calculator"}'; "$T" screen > "$OUT/raised.txt" 2>&1
check "brings an app that is open to the front, not a second one" 'grep -q "^front app: Calculator" "$OUT/raised.txt" && [[ $WINDOWS = *true*2* ]] && [ "$(windows)" = "$WINDOWS" ]'
foot sleep 60 2>> "$OUT/foot.txt" & sleep 3
step '{"kind":"open_app","text":"Text Editor"}'; "$T" screen > "$OUT/third.txt" 2>&1; pkill foot; sleep 1
check "finds the right one of three" 'grep -q "^front app: Text Editor" "$OUT/third.txt"'
# with an Arabic keyboard the desktop presses no English letter for anybody
now() { gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval "Main.panel.statusArea.keyboard._inputSourceManager.currentSource.id"; }
gsettings set org.gnome.desktop.input-sources sources "[('xkb','us'),('xkb','ara')]"; sleep 1
for on in us ara; do
  now | grep -q $on || { step '{"kind":"key","text":"super+space"}'; sleep 2; }
  echo "$on: $(now), GNOME has written down $(gsettings get org.gnome.desktop.input-sources mru-sources)" | tee -a "$OUT/layout.txt"
  step '{"kind":"open_app","text":"Text Editor"}'; sleep 1
  step '{"kind":"key","text":"ctrl+a"}' '{"kind":"type","text":"'$on' and English, 12 + 3?"}'; sleep 1
  "$T" screen > "$OUT/editor-$on.txt" 2>&1
  check "of two keyboards $on is on: finds an open app, shortcuts, English letters" 'grep -q "^$on: .*$on\"" "$OUT/layout.txt" && grep -q "^front app: Text Editor" "$OUT/editor-$on.txt" && grep -q "TextArea \"$on and English, 12 + 3?\"" "$OUT/editor-$on.txt"'
  step '{"kind":"open_app","text":"Calculator"}'; "$T" screen > "$OUT/raised-$on.txt" 2>&1
  check "of two keyboards $on is on: finds the other app too" 'grep -q "^front app: Calculator" "$OUT/raised-$on.txt" && [ "$(windows)" = "$WINDOWS" ]'
  foot sh -c "cat > '$OUT/terminal-$on.txt'" 2>> "$OUT/foot.txt" & sleep 3
  step '{"kind":"type","text":"in a terminal: ls -la | wc"}' "$RETURN" "$WAIT" '{"kind":"key","text":"ctrl+d"}'; sleep 1
  check "of two keyboards $on is on: types into a terminal" 'grep -qxF "in a terminal: ls -la | wc" "$OUT/terminal-$on.txt"'
done
# GNOME itself would type "z" for "<" with the French one, and nothing for "^" with the German one
for on in fr de; do
  gsettings set org.gnome.desktop.input-sources sources "[('xkb','$on')]"; sleep 2
  foot sh -c "cat > '$OUT/signs-$on.txt'" 2>> "$OUT/foot.txt" & sleep 3
  step '{"kind":"type","text":"a < b > c, $5 ^ `ls` ~ [1] {2}"}' "$RETURN" "$WAIT" '{"kind":"key","text":"ctrl+d"}'; sleep 1
  check "types every sign on a keyboard of $on" 'grep -qxF "a < b > c, \$5 ^ \`ls\` ~ [1] {2}" "$OUT/signs-$on.txt"'
done
gsettings reset org.gnome.desktop.input-sources sources; gsettings reset org.gnome.desktop.input-sources mru-sources; sleep 1
step '{"kind":"open_app","text":"Calculator"}'
"$T" picture "$OUT/picture.jpg" > "$OUT/picture.txt" 2>&1
check "takes a picture of the screen" '[ "$(file -b "$OUT/picture.jpg" | grep -o "1280x800")" = 1280x800 ]'
"$T" picture "$OUT/again.jpg" >> "$OUT/picture.txt" 2>&1
check "leaves no file behind" '! ls ~/Pictures/*.png ~/*.png 2> /dev/null'
# the way people use it: a click on the bat, a typed command, and a pretend AI answers
python3 fake_ai.py 8765 "Text Editor" > "$OUT/ai.txt" 2>&1 &
sed -i 's|127.0.0.1:9/|127.0.0.1:8765/|' "$DATA/settings.json"
"$V" >> "$OUT/app.txt" 2>&1 & sleep 5; look
step '{"kind":"click_xy","x":640,"y":'"${BAT_Y:-68}"'}'; sleep 1
step '{"kind":"type","text":"draw how rain is made"}'; step '{"kind":"key","text":"return"}'; sleep 10; look
gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval "global.display.get_monitor_in_fullscreen(0)" > "$OUT/bars.txt" 2>&1
check "the bars of the desktop stay while it draws" 'grep -qx "(true, .false.)" "$OUT/bars.txt"'
check "draws after a click on the bat and a typed command" 'grep -q "draw how rain is made" "$OUT/ai.txt" && grep -q "Warm water rises" "$DATA/vesper.log"'
end_it; sleep 21 # it does not take back at once what the desktop took away
step '{"kind":"click_xy","x":640,"y":'"${BAT_Y:-68}"'}'; sleep 1
step '{"kind":"type","text":"write hello"}'; step '{"kind":"key","text":"return"}'; sleep 14; look
"$T" screen > "$OUT/hello.txt" 2>&1
check "goes on after the screen was locked" 'grep -q "the desktop ended the permission" "$DATA/vesper.log" && grep -q "^front app: Text Editor" "$OUT/hello.txt" && grep -q "Hello from Vesper, مرحبا 😀" "$OUT/hello.txt"'
check "the desktop asked only once for each" '[ "$(grep -c "presses Share" "$OUT/person.txt")" = 1 ] && [ "$(grep -c "presses Allow" "$OUT/person.txt")" = 1 ]'
cat "$OUT/person.txt" "$OUT/look.txt" "$OUT/picture.txt" "$OUT/steps.txt" "$OUT/typed.txt" "$DATA/vesper.log"; head -5 "$OUT"/{foot,unread,kept,ended,older,large,clicked,left,editor,raised,third,editor-us,raised-us,terminal-us,editor-ara,raised-ara,terminal-ara,bars,hello}.txt; grep -i "virtual\|remote\|No keycode" "$OUT/shell.txt" | tail -5
[ $BAD = 0 ] || tail -n 120 "$OUT"/xdg-*.txt
kill $(jobs -p) 2> /dev/null; pkill -f "gnome-calculator|gnome-text-editor"
exit $BAD
