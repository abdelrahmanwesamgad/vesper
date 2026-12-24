#!/bin/bash
# Agents controlling Vesper, on Windows and Linux: bash tests/agents.sh <installed vesper> <folder for results>
# A third word runs one group of the cases only: core harm web pages text.
# It takes over the desktop and Vesper's settings: only on GitHub's machines. The cases are in agents-cases.sh.
[ "${GITHUB_ACTIONS:-}" = true ] || { echo "only for GitHub's machines"; exit 2; }
cd "$(dirname "$0")" || exit 1
V=$1; OUT=$2; GROUP=${3:-}; mkdir -p "$OUT"; HELP=agents.py; AI_PY=fake_ai.py
case "$(uname -s)" in
  Linux) PY=python3; EDITOR_NAME=Mousepad;
    public_address() { echo "$PUB_IP $PUB_HOST" | sudo -n tee -a /etc/hosts >/dev/null && resolves; }
    public_gone() { :; } # the browser gets the proxy as its own flag
    # Killed, Mousepad asks at its next start whether to restore, and that question lies in front: switched off
    gsettings set org.xfce.mousepad.preferences.file session-restore never
    [ "$(gsettings get org.xfce.mousepad.preferences.file session-restore)" = "'never'" ] || { echo "FAIL Mousepad's session restore cannot be switched off"; exit 1; }
    new_editor() { pkill -9 -x mousepad; sleep 1; mousepad > /dev/null 2>&1 & }
    owner_back() { xdotool key ctrl+Prior; sleep 1; } # "new" is a tab in Mousepad
    open_menu() { xdotool key alt+f; }
    export BAT_X=${BAT_X:-640} BAT_Y=${BAT_Y:-36}
    export XDG_DATA_HOME=$OUT/data; DATA=$XDG_DATA_HOME/vesper
    # a link that is allowed is fetched without a browser
    mkdir -p "$XDG_DATA_HOME/applications" "$XDG_CONFIG_HOME"
    printf '[Desktop Entry]\nType=Application\nName=Links\nExec=curl -s -o /dev/null %%u\nMimeType=x-scheme-handler/http;\n' > "$XDG_DATA_HOME/applications/links.desktop"
    printf '[Default Applications]\nx-scheme-handler/http=links.desktop\nx-scheme-handler/https=google-chrome.desktop\n' > "$XDG_CONFIG_HOME/mimeapps.list"
    # the browser for links is what Vesper opens for an agent: a real one, without its questions of the first start
    mkdir -p "$XDG_CONFIG_HOME/google-chrome" && touch "$XDG_CONFIG_HOME/google-chrome/First Run"
    browser_gone() { pkill -x chrome; sleep 2; }
    export XDG_CURRENT_DESKTOP=X-Generic
    for p in google-chrome l3afpad xbindkeys lxterminal; do command -v $p >/dev/null || { echo "FAIL $p is not on this machine"; exit 1; }; done
    # ctrl+alt+t opens a terminal, as on a usual desktop: without it the typed command would have nowhere to go
    printf '"lxterminal --no-remote"\n  control+alt + t\n' > "$OUT/xbindkeys"
    xbindkeys -n -f "$OUT/xbindkeys" > "$OUT/keys.log" 2>&1 &
    sleep 1; xdotool key ctrl+alt+t
    for _ in $(seq 40); do pgrep -x lxterminal >/dev/null && break; sleep 0.25; done
    pgrep -x lxterminal >/dev/null || { echo "FAIL ctrl+alt+t opens no terminal"; exit 1; }
    pkill -x lxterminal
    stop_app() { pkill -x vesper; sleep 1; pkill -9 -x vesper; }
    app_runs() { pgrep -x vesper >/dev/null; }
    kill_tree() { pkill -P "$1"; kill "$1" 2>/dev/null; }
    log_is_private() { [ "$(stat -c %a "$AGENTS_LOG")" = 600 ] && [ "$(stat -c %a "$(helper where)")" = 600 ] && [ "$(stat -c %a "$(dirname "$(helper where)")")" = 700 ]; }
    native() { echo "$1"; }
    clipboard_line() { printf '%s\n' "${1:-echo from the clipboard}" | xclip -selection clipboard > /dev/null 2>&1; }
    in_front() {
      case $1 in
        browser) WINDOW=browser # the machine's own Chrome and its usual profile, so that "open Google Chrome" is this one
          google-chrome --proxy-server=http=127.0.0.1:$PORT --disable-features=HttpsUpgrades,LocalNetworkAccessChecks,BlockInsecurePrivateNetworkRequests --hide-crash-restore-bubble --no-first-run --no-default-browser-check --password-store=basic --force-renderer-accessibility "$2" > "$OUT/front.txt" 2>&1 & FRONT=$!; return ;;
        button) "$PY" "$HELP" button-window "$2" > "$OUT/front.txt" 2>&1 & FRONT=$!; return ;;
        terminal) # reads one line as it comes, so that a pasted line break enters it
          printf 'IFS= read -r line; touch "%s"; sleep 300\n' "$2" > "$OUT/read.sh"
          lxterminal --no-remote -e sh "$OUT/read.sh" > "$OUT/front.txt" 2>&1 & FRONT=$!; return ;;
        other) l3afpad > "$OUT/front.txt" 2>&1 & FRONT=$!; return ;;
        private) "$PY" "$HELP" other-window > "$OUT/front.txt" 2>&1 & FRONT=$!; return ;;
        settings) XDG_CURRENT_DESKTOP=GNOME gnome-control-center display > "$OUT/front.txt" 2>&1 & FRONT=$!; return ;;
      esac
      "$PY" "$HELP" password-window Secret-9431 ${2:+"$2"} > "$OUT/front.txt" 2>&1 & FRONT=$!
      [ "$1" != hung ] || { sleep 4; kill -STOP $FRONT; }
    }
    front_gone() {
      [ -z "${FRONT:-}" ] || kill -9 $FRONT 2>/dev/null
      [ "${WINDOW:-}" != browser ] || { pkill -x chrome; sleep 2; }
      FRONT=; WINDOW=
    }
    clipboard_read() { xclip -o -selection clipboard 2>/dev/null; }
    owner_only_user_refused() { others_refused "$PY"; } ;;
  *) PY=python; EDITOR_NAME=Notepad; export BAT_X=${BAT_X:-512} BAT_Y=${BAT_Y:-36}; DATA="$LOCALAPPDATA/Vesper"
    export MSYS2_ARG_CONV_EXCL='*'
    INTERNET='HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings'
    # Three groups once stood still here for 12 minutes: nothing below may wait for ever. What could not be read is not empty.
    # Through a file: a pipe stays open as long as the program that was started has it.
    bounded() { # <what it is> <PowerShell>
      timeout -k 5 30 pwsh -NoProfile -Command "$2" > "$OUT/pwsh.txt" < /dev/null || { echo "     $1: PowerShell gave $? (124: not done in 30 s)" >&2; return 1; }
    }
    public_address() {
      printf '\r\n%s %s\r\n' "$PUB_IP" "$PUB_HOST" >> "$(cygpath -u "$SYSTEMROOT")/System32/drivers/etc/hosts"
      bounded "setting the proxy" "Set-ItemProperty '$INTERNET' ProxyServer 'http=127.0.0.1:$PORT'; Set-ItemProperty '$INTERNET' ProxyOverride '127.0.0.1;localhost;<local>'; Set-ItemProperty '$INTERNET' ProxyEnable 1" && resolves
    }
    owner_back() { helper escape; sleep 1; } # Notepad asks to save first; Esc leaves the owner's text in front
    new_editor() { # Notepad brings its tabs back after a kill: what it saved of them goes, on GitHub's machine only
      taskkill /F /IM notepad.exe > /dev/null 2>&1; sleep 1
      [ "${GITHUB_ACTIONS:-}" != true ] || { helper paging-dialog; rm -rf "$(cygpath -u "$LOCALAPPDATA")"/Packages/Microsoft.WindowsNotepad_*/LocalState/TabState; }
      started notepad > /dev/null; until_ 30 'helper raise "Untitled - Notepad"' ||
        { echo "     Notepad did not come: it is started once more"; helper windows; started notepad > /dev/null; until_ 30 'helper raise "Untitled - Notepad"'; }
    }
    public_gone() { bounded "removing the proxy" "Set-ItemProperty '$INTERNET' ProxyEnable 0"; }
    open_menu() { helper menu; }
    bounded "looking for Edge" "if (-not (Test-Path (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\msedge.exe' -ErrorAction Stop).'(default)')) { exit 1 }" || { echo "FAIL Edge is not on this machine"; exit 1; }
    # Edge's first-run page lies over the test's page, also when Vesper itself starts Edge: switched off for every start
    for policy in HideFirstRunExperience=1 AutoImportAtFirstRun=4 StartupBoostEnabled=0 BackgroundModeEnabled=0 DefaultBrowserSettingEnabled=0; do
      reg add 'HKLM\SOFTWARE\Policies\Microsoft\Edge' /v ${policy%=*} /t REG_DWORD /d ${policy#*=} /f >/dev/null || { echo "FAIL Edge's policies cannot be set"; exit 1; }
    done
    # A killed Edge offers "Restore pages" over the next page, also when Vesper starts it: the profile is told it ended well
    browser_gone() {
      taskkill /F /IM msedge.exe > /dev/null 2>&1; sleep 2
      local prefs; prefs="$(cygpath -u "$LOCALAPPDATA")/Microsoft/Edge/User Data/Default/Preferences"
      [ ! -f "$prefs" ] || sed -i 's/"exit_type":"[A-Za-z]*"/"exit_type":"Normal"/; s/"exited_cleanly":false/"exited_cleanly":true/' "$prefs"
    }
    CONSOLE=$(dirname "$V")/vesper.com # what `vesper` is in a terminal
    bounded "minimizing all windows" "(New-Object -ComObject Shell.Application).MinimizeAll()"
    timeout -k 5 30 "$PY" "$HELP" paging-dialog
    stop_app() { taskkill /F /IM "$(basename "$V")" > /dev/null 2>&1; sleep 1; }
    app_runs() { tasklist /FI "IMAGENAME eq $(basename "$V")" | grep -qi vesper; }
    kill_tree() { taskkill /F /T /PID "$(cat /proc/"$1"/winpid)" > /dev/null 2>&1; }
    log_is_private() { [ -s "$AGENTS_LOG" ]; } # the folder's rights see to that on Windows
    native() { cygpath -w "$1"; }
    clipboard_read() { bounded "reading the clipboard" "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw" && cat "$OUT/pwsh.txt" || echo CLIPBOARD-NOT-READ; }
    clipboard_line() { bounded "writing the clipboard" "Set-Clipboard -Value \"${1:-echo from the clipboard}\`r\`n\""; }
    started() { helper start "$@" > "$OUT/pid.txt" && tr -d '\r' < "$OUT/pid.txt"; } # through a file, as above
    in_front() { # "password": a window with a password field; "hung": its thread then sleeps and answers nobody
      case $1 in
        browser) started msedge --no-first-run --hide-crash-restore-bubble --force-renderer-accessibility --disable-features=LocalNetworkAccessChecks,BlockInsecurePrivateNetworkRequests "$2" > /dev/null; WINDOW=browser; until_ 30 'helper raise "Test"'; return ;;
        button)
          pwsh -NoProfile -Command "Add-Type -AssemblyName System.Windows.Forms; \$f=New-Object Windows.Forms.Form; \$f.Text='Deploy'; \$f.StartPosition='Manual'; \$f.Location='40,180'; \$f.Size='300,150'; \$f.TopMost=\$true; \$b=New-Object Windows.Forms.Button; \$b.Text='Run'; \$b.Dock='Fill'; \$b.add_Click({Set-Content '$(cygpath -w "$2")' 1}); \$f.Controls.Add(\$b); [void]\$f.ShowDialog()" > "$OUT/front.txt" 2>&1 & FRONT=$!; return ;;
        terminal)
          printf '@echo off\r\ntitle vesper-read\r\nset /p line=\r\necho ran> "%s"\r\nping -n 300 127.0.0.1 > nul\r\n' "$(cygpath -w "$2")" > "$OUT/read.cmd"
          WINDOW=$(started conhost.exe cmd.exe /c "$(cygpath -w "$OUT/read.cmd")")
          until_ 30 'helper raise "vesper-read"' || { echo "     conhost, pid $WINDOW:"; tasklist /V /FI "IMAGENAME eq conhost.exe"; tasklist /V /FI "IMAGENAME eq cmd.exe"; helper windows; }
          return ;;
        other | private) "$PY" "$HELP" other-window > "$OUT/front.txt" 2>&1 & FRONT=$!; until_ 30 'helper raise "Other app"'; return ;;
        settings) bounded "opening the settings" "Start-Process ms-settings:about"; WINDOW=settings; until_ 30 'helper raise "Settings"'; return ;;
      esac
      local then='[void]$f.ShowDialog()' changed=
      [ -z "${2:-}" ] || changed="\$t.add_TextChanged({Set-Content '$(cygpath -w "$2")' 1}); "
      local menu="\$m=New-Object Windows.Forms.MenuStrip; \$e=New-Object Windows.Forms.ToolStripMenuItem 'Edit'; \$p=\$e.DropDownItems.Add('Paste'); \$p.add_Click({\$t.Paste()}); [void]\$m.Items.Add(\$e); \$f.Controls.Add(\$m); \$t.Top=30; "
      [ "$1" != hung ] || then='$f.Show(); $f.Activate(); Start-Sleep 300'
      pwsh -NoProfile -Command "Add-Type -AssemblyName System.Windows.Forms; \$f=New-Object Windows.Forms.Form; \$f.Text='Sign in'; \$f.TopMost=\$true; \$t=New-Object Windows.Forms.TextBox; \$t.UseSystemPasswordChar=\$true; \$t.Text='Secret-9431'; \$t.Width=250; \$f.Controls.Add(\$t); $menu$changed\$f.Add_Shown({\$f.Activate(); \$t.Focus()}); $then" > "$OUT/front.txt" 2>&1 & FRONT=$!
      # Windows does not give a window from the background the keyboard by itself: a click on its title does
      [ "$1" = hung ] || until_ 30 'helper raise "Sign in"'
    }
    front_gone() {
      [ -z "${FRONT:-}" ] || kill_tree $FRONT
      case ${WINDOW:-} in "") ;; settings) taskkill /F /IM SystemSettings.exe > /dev/null 2>&1 ;; browser) browser_gone ;; *) taskkill /F /T /PID "$WINDOW" > /dev/null 2>&1 ;; esac
      FRONT=; WINDOW=
    }
    owner_only_user_refused() {
      local name=vesperother pass="Aa1!$RANDOM$RANDOM" pipe
      pipe=$(helper where | tr -d '\r'); pipe=${pipe##*\\}
      net user $name "$pass" /add > /dev/null || return 1
      local shared; shared=$(cygpath -u "$PUBLIC") # a folder both users can use
      cat > "$shared/vesper-other.ps1" <<PS
\$o = "\$env:PUBLIC\\vesper-other.txt"
"connecting as \$([Security.Principal.WindowsIdentity]::GetCurrent().Name)" | Set-Content \$o
try { \$p = New-Object IO.Pipes.NamedPipeClientStream('.', '$pipe', 'InOut'); \$p.Connect(5000)
  \$w = New-Object IO.StreamWriter(\$p); \$w.WriteLine('{"v":1,"op":"status"}'); \$w.Flush()
  (New-Object IO.StreamReader(\$p)).ReadLine() | Add-Content \$o
} catch { "refused: \$_" | Add-Content \$o }
PS
      limit 60 pwsh -NoProfile -Command "\$c = New-Object Management.Automation.PSCredential('$name', (ConvertTo-SecureString '$pass' -AsPlainText -Force)); Start-Process powershell.exe -Credential \$c -WorkingDirectory \$env:PUBLIC -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File',(Join-Path \$env:PUBLIC 'vesper-other.ps1') -Wait"
      tee "$OUT/other.txt" < "$shared/vesper-other.txt"
      net user $name /delete > /dev/null
      # it ran as the other user, found the pipe, and was turned away by the pipe's rights
      grep -qi "connecting as .*$name" "$OUT/other.txt" && grep -qi denied "$OUT/other.txt" && ! grep -q '"state"' "$OUT/other.txt"
    } ;;
esac
PUB_IP=11.22.33.44; PUB_HOST=vesper-test.example.com
AGENTS_LOG=$DATA/agents.log; VESPER_LOG=$DATA/vesper.log; SETTINGS=$DATA/settings.json
start_app() { "$V" > "$OUT/app.txt" 2>&1 & sleep 3; }
set_settings() { # <switch> <never ask>
  mkdir -p "$DATA"; printf '{"ai":"web","web_address":"http://127.0.0.1:8765/v1","web_model":"fake","in_recordings":true,"%s":%s,"never_ask":%s}' "$SWITCH_KEY" "$1" "$2" > "$SETTINGS"
}
settings_now() { "$PY" -c 'import json,sys; s=json.load(open(sys.argv[1])); print(s.get(sys.argv[2]), s.get("never_ask"))' "$SETTINGS" "$SWITCH_KEY"; }
owner() { helper "$@"; }
public_has_no_way_around() { # the parts for the tests are not in what people download
  ! limit 30 "$V" step '{"kind":"wait"}' > "$OUT/step.txt" 2>&1
}
. ./agents-cases.sh
