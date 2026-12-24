#!/bin/bash
# Agents controlling Vesper on the Mac, with the installed app: tests/agents.sh [folder for results]
# A second word runs one group of the cases only: core harm web pages text.
# It changes Vesper's settings and takes over the screen: only on GitHub's Macs. The cases are in pc/tests/agents-cases.sh.
[ "${GITHUB_ACTIONS:-}" = true ] || { echo "only for GitHub's Macs"; exit 2; }
cd "$(dirname "$0")" || exit 1
V=/Applications/Vesper.app/Contents/MacOS/Vesper; OUT=${1:-$RUNNER_TEMP/agents}; GROUP=${2:-}; mkdir -p "$OUT"
PY=python3; EDITOR_NAME=TextEdit; HELP=$PWD/../pc/tests/agents.py; AI_PY=$PWD/../pc/tests/fake_ai.py
for app in /Applications/Safari.app /System/Applications/Dictionary.app; do [ -d $app ] || { echo "FAIL $app is not on this Mac"; exit 1; }; done
DATA="$HOME/Library/Application Support/Vesper"; AGENTS_LOG=$HOME/Library/Logs/agents.log; VESPER_LOG=$HOME/Library/Logs/Vesper.log
PUB_IP=11.22.33.44; PUB_HOST=vesper-test.example.com
public_address() { # Safari takes the system's web proxy
  echo "$PUB_IP $PUB_HOST" | sudo -n tee -a /etc/hosts >/dev/null || return 1
  local device; device=$(route -n get default | awk '/interface:/{print $2}')
  SERVICE=$(networksetup -listnetworkserviceorder | grep -B1 "Device: $device)" | head -n 1 | sed 's/^([^)]*) //')
  BYPASS=$(networksetup -getproxybypassdomains "$SERVICE") || return 1
  case $BYPASS in *"aren't any"*) BYPASS=Empty ;; esac
  sudo -n networksetup -setwebproxy "$SERVICE" 127.0.0.1 $PORT && sudo -n networksetup -setproxybypassdomains "$SERVICE" 127.0.0.1 localhost &&
    dscacheutil -q host -a name $PUB_HOST | grep -q "ip_address: $PUB_IP\$" # not with Python: macOS asked whether it may use the local network
}
public_gone() {
  [ -n "${BYPASS:-}" ] || return 0
  sudo -n networksetup -setwebproxystate "$SERVICE" off
  set -f; sudo -n networksetup -setproxybypassdomains "$SERVICE" $BYPASS; set +f
}
open_menu() { owner menu; }
browser_gone() { pkill -9 -x Safari; sleep 1; }
OWNER=$RUNNER_TEMP/owner; swiftc -swift-version 5 owner.swift -o "$OWNER" || exit 1
owner() { limit 30 "$OWNER" "$@"; }
system_questions() { owner prompts; }
# TextEdit is to come up empty after it was killed: no restored windows, no Open panel
defaults write com.apple.TextEdit ApplePersistenceIgnoreState -bool true
defaults write com.apple.TextEdit NSShowAppCentricOpenPanelInsteadOfUntitledDocument -bool false
# what the tests type must arrive as typed
for substitution in NSAutomaticCapitalizationEnabled NSAutomaticSpellingCorrectionEnabled NSAutomaticPeriodSubstitutionEnabled; do defaults write -g $substitution -bool false; done
new_editor() {
  pkill -9 -x TextEdit; sleep 1
  # a killed TextEdit brings its unsaved note back, which ApplePersistenceIgnoreState does not stop. Never on a person's Mac
  local data=$HOME/Library/Containers/com.apple.TextEdit/Data/Library
  [ "${GITHUB_ACTIONS:-}" != true ] || limit 10 rm -rf "$data/Autosave Information" "$data/Saved Application State"
  open -a TextEdit
}
owner_back() { owner back; sleep 1; } # "new" is a window in TextEdit
set_settings() { # <switch> <never ask>
  defaults write local.vesper ai web; defaults write local.vesper aiAddress http://127.0.0.1:8765/v1; defaults write local.vesper aiModel fake
  defaults write local.vesper "$SWITCH_KEY" -bool "$1"; defaults write local.vesper bypass -bool "$2"
}
settings_now() { echo "$(defaults read local.vesper "$SWITCH_KEY") $(defaults read local.vesper bypass)"; }
start_app() { # not `open`: this way it has the shell's Accessibility
  "$V" > "$OUT/app.txt" 2>&1 & sleep 3
  [ -n "${REFUSED:-}" ] || { limit 120 "$OWNER" refuse; REFUSED=1; } # macOS remembers it
}
stop_app() { pkill -f 'Vesper.app/Contents/MacOS/Vesper$'; sleep 1; pkill -9 -f 'Vesper.app/Contents/MacOS/Vesper$'; }
app_runs() { pgrep -f 'Vesper.app/Contents/MacOS/Vesper$' >/dev/null; }
kill_tree() { pkill -P "$1"; kill "$1" 2>/dev/null; }
log_is_private() { [ "$(stat -f %Lp "$AGENTS_LOG")" = 600 ] && [ "$(stat -f %Lp "$DATA/agents.sock")" = 600 ] && [ "$(stat -f %Lp "$DATA")" = 700 ]; }
native() { echo "$1"; }
clipboard_line() { printf '%s\n' "${1:-echo from the clipboard}" | pbcopy; }
in_front() {
  case $1 in
    browser) open -a Safari "$2"; APP=Safari; return ;;
    button) "$OWNER" button "$2" > "$OUT/front.txt" 2>&1 & FRONT=$!; return ;;
    terminal) # reads one line as it comes, so that a pasted line break enters it
      printf '#!/bin/sh\nIFS= read -r line; touch "%s"; sleep 300\n' "$2" > "$OUT/read.command"; chmod +x "$OUT/read.command"
      open -a Terminal "$OUT/read.command"; APP=Terminal; return ;;
    other) open -a Dictionary; APP=Dictionary; return ;;
    private) open -a Safari "$2"; APP=Safari; return ;; # its History menu holds the titles of pages
    settings) open -a "System Settings"; APP="System Settings"; return ;;
  esac
  "$OWNER" window Secret-9431 ${2:+"$2"} > "$OUT/front.txt" 2>&1 & FRONT=$!
  [ "$1" != hung ] || { sleep 4; kill -STOP $FRONT; }
}
front_gone() {
  [ -z "${FRONT:-}" ] || kill -9 $FRONT 2>/dev/null
  [ -z "${APP:-}" ] || pkill -9 -x "$APP"
  FRONT=; APP=
}
clipboard_read() { LC_ALL=en_US.UTF-8 pbpaste; }
if [ "${GROUP:-core}" = core ]; then open -a TextEdit; sleep 5; perl -e 'alarm shift; exec @ARGV' 90 "$OWNER" menutime; pkill -9 -x TextEdit; fi
owner_only_user_refused() { others_refused /usr/bin/python3; }
. ../pc/tests/agents-cases.sh
