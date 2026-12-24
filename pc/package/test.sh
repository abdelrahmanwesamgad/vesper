#!/bin/bash
# Installs and removes the packages in this folder as a user would: package/test.sh <folder>
set -euxo pipefail
cd "$1"
if [ "${OS:-}" = Windows_NT ]; then
  export MSYS2_ARG_CONV_EXCL='*'; APP="$LOCALAPPDATA/Programs/Vesper"
  # it ended once with 127 and not a word: then its own log tells more
  ./Vesper-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=setup.log || { echo "the setup ended with $?"; tail -40 setup.log; exit 1; }
  rm -f setup.log # everything in this folder gets published
  "$APP/Vesper.exe" version | grep vesper
  [ -f "$APPDATA/Microsoft/Windows/Start Menu/Programs/Vesper.lnk" ]
  "$APP/vesper.com" version | grep vesper # the one for terminals: it waits, and passes on output and exit code
  code=0; "$APP/vesper.com" do || code=$?
  [ "$code" = 2 ]
  # and the word alone in a new terminal is that one
  new="\$env:Path = [Environment]::GetEnvironmentVariable('Path','User')"
  powershell.exe -NoProfile -Command "$new; \$said = vesper version; if (\$said -notmatch '^vesper ') { exit 1 }"
  code=0; powershell.exe -NoProfile -Command "$new; vesper do; exit \$LASTEXITCODE" || code=$?
  [ "$code" = 2 ]
  "$APP/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
  for _ in $(seq 30); do [ -e "$APP/Vesper.exe" ] || break; sleep 1; done
  [ ! -e "$APP/Vesper.exe" ]
  [ ! -e "$APP/vesper.com" ]
  if reg query 'HKCU\Environment' /v Path | grep -iF 'Programs\Vesper'; then echo "still in PATH"; exit 1; fi
else
  sudo apt-get install -qy ./vesper_amd64.deb desktop-file-utils
  /usr/bin/vesper version | grep vesper
  desktop-file-validate /usr/share/applications/vesper.desktop
  sudo apt-get remove -qy vesper
  W=$(mktemp -d); tar -xzf vesper-linux-x64.tar.gz -C "$W"
  "$W/vesper/install.sh"
  "$HOME/.local/bin/vesper" version | grep vesper
  desktop-file-validate "$HOME/.local/share/applications/vesper.desktop"
  "$W/vesper/install.sh" remove
  [ ! -e "$HOME/.local/bin/vesper" ]
fi
echo "ok   the packages install and go away again"
