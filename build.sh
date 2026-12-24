#!/bin/sh
# builds Vesper.app, runs the self-check, installs it
# --no-install: stop before installing; --install: only install what was built, and open it (both used by the automatic update)
# --trial: trial/Vesper.app for the tests, which takes commands from the terminal without the switch for agents; never installed
set -e
case "$#$1" in 0|1--no-install|1--install|1--trial) ;; # the updates of versions already out there call these
  *) echo "usage: ./build.sh [--no-install | --install | --trial]" >&2; [ "$*" = --help ] || exit 2; exit 0 ;; esac
cd "$(dirname "$0")"
install() { # the app that runs lives in /Applications
  # -a: during an update Vesper itself started this script, and such a process is skipped otherwise
  pkill -a -f 'Vesper.app/Contents/MacOS/Vesper$' || true
  for _ in $(seq 1 30); do pgrep -a -f 'Vesper.app/Contents/MacOS/Vesper$' >/dev/null || break; sleep 0.1; done # else a quick open fails
  ditto Vesper.app /Applications/Vesper.app
  rm -rf Vesper.app   # one copy only, so permissions and Spotlight point at the right one
  # the `vesper` command for scripts and AI agents. Not a link: any other word would start a second Vesper. A vesper that is not ours stays.
  local c="$HOME/.local/bin/vesper"
  if [ -d "$HOME/.local/bin" ] && { [ ! -e "$c" ] && [ ! -L "$c" ] || grep -qs '^# added by Vesper' "$c"; }; then
    cat > "$c" <<'E' && chmod +x "$c" || true
#!/bin/sh
# added by Vesper's build.sh
case "$1" in do|screen|status|stop|mcp) exec /Applications/Vesper.app/Contents/MacOS/Vesper "$@" ;; esac
echo 'usage: vesper do "text" | screen | status | stop | mcp' >&2
exit 2
E
  fi
}
if [ "$1" = --install ]; then
  ./Vesper.app/Contents/MacOS/Vesper --selftest
  install || true # also after a failed copy something must run again
  exec open /Applications/Vesper.app
fi
mkdir -p Vesper.app/Contents/MacOS
cat > Vesper.app/Contents/Info.plist <<'E'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.vesper</string>
<key>CFBundleName</key><string>Vesper</string>
<key>CFBundleExecutable</key><string>Vesper</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
<key>CFBundleIconFile</key><string>icon</string>
<key>NSMicrophoneUsageDescription</key><string>Vesper listens after you press its shortcut, until you stop it.</string>
<key>NSSpeechRecognitionUsageDescription</key><string>Vesper turns your speech into commands.</string>
</dict></plist>
E
# the version, for the automatic update; none when files were changed by hand
C=$(git rev-parse HEAD 2>/dev/null || true)
[ -n "$C" ] && [ -z "$(git status --porcelain --untracked-files=no)" ] && /usr/libexec/PlistBuddy -c "Add :VesperCommit string $C" Vesper.app/Contents/Info.plist
mkdir -p Vesper.app/Contents/Resources
rm -rf Vesper.app/Contents/Resources/texts && cp -R texts Vesper.app/Contents/Resources/
TRIAL=; [ "$1" != --trial ] || TRIAL=-DTRIAL
swiftc -O -swift-version 5 Vesper.swift AI.swift Hearing.swift Settings.swift Avatar.swift Texts.swift Agents.swift AgentRules.swift Client.swift Mcp.swift -parse-as-library $TRIAL -o Vesper.app/Contents/MacOS/Vesper
# the icon is drawn by the app itself
I=$(mktemp -d)/icon.iconset; mkdir -p "$I"
./Vesper.app/Contents/MacOS/Vesper --icon "$I/big.png"
for s in 16 32 128 256 512; do
  sips -z $s $s "$I/big.png" --out "$I/icon_${s}x$s.png" >/dev/null
  sips -z $((s*2)) $((s*2)) "$I/big.png" --out "$I/icon_${s}x$s@2x.png" >/dev/null
done
mv "$I/big.png" "$I/../big.png"
iconutil -c icns "$I" -o Vesper.app/Contents/Resources/icon.icns
# a real identity keeps the granted permissions across rebuilds; ad-hoc (-) loses them
ID=$(security find-identity -v -p codesigning | awk '/Apple Development/{print $2; exit}')
[ -z "$TRIAL" ] || ID=- # it must not have the permissions of the real one
codesign --force --sign "${ID:--}" Vesper.app
./Vesper.app/Contents/MacOS/Vesper --selftest
if [ -n "$TRIAL" ]; then rm -rf trial; mkdir trial; mv Vesper.app trial/; exit; fi
[ "$1" = --no-install ] || install
