#!/bin/bash
# Installs and removes the packages in this folder as a user would: package/test.sh <folder>
set -euxo pipefail
cd "$1"
if [ "${OS:-}" = Windows_NT ]; then
  export MSYS2_ARG_CONV_EXCL='*'; APP="$LOCALAPPDATA/Programs/Vesper"
  ./Vesper-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
  "$APP/Vesper.exe" version | grep vesper
  [ -f "$APPDATA/Microsoft/Windows/Start Menu/Programs/Vesper.lnk" ]
  "$APP/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
  for _ in $(seq 30); do [ -e "$APP/Vesper.exe" ] || break; sleep 1; done
  [ ! -e "$APP/Vesper.exe" ]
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
