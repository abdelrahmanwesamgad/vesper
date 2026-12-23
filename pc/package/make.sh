#!/bin/bash
# Makes what people download, from target/release: package/make.sh <empty folder>
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p "$1"; OUT=$(cd "$1" && pwd)
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ "${GITHUB_REF_TYPE:-}" != tag ] || [ "$GITHUB_REF_NAME" = "v$VERSION" ] || { echo "the tag is $GITHUB_REF_NAME, the version is $VERSION"; exit 1; }
if [ "${OS:-}" = Windows_NT ]; then
  python package/licenses.py x86_64-pc-windows-msvc "$OUT/LICENSES.txt"
  cp target/release/vesper.exe "$OUT/Vesper.exe" # also what an installed Vesper updates itself with
  MSYS2_ARG_CONV_EXCL='*' "/c/Program Files (x86)/Inno Setup 6/ISCC.exe" /Qp "/DVersion=$VERSION" "/DOut=$(cygpath -w "$OUT")" 'package\vesper.iss'
else
  W=$(mktemp -d); T=$W/vesper; D=$W/deb
  mkdir -p "$T" "$D/DEBIAN" "$D/usr/bin" "$D/usr/share/applications" "$D/usr/share/icons/hicolor/256x256/apps" "$D/usr/share/doc/vesper"
  python3 package/licenses.py x86_64-unknown-linux-gnu "$T/LICENSES.txt"
  install -m 755 target/release/vesper package/install.sh "$T"
  install -m 644 package/vesper.desktop icon.png "$T"
  tar -C "$W" --owner=0 --group=0 -czf "$OUT/vesper-linux-x64.tar.gz" vesper
  install -m 755 target/release/vesper "$D/usr/bin"
  install -m 644 package/vesper.desktop "$D/usr/share/applications"
  install -m 644 icon.png "$D/usr/share/icons/hicolor/256x256/apps/vesper.png"
  install -m 644 "$T/LICENSES.txt" "$D/usr/share/doc/vesper/copyright"
  cat > "$D/DEBIAN/control" <<C
Package: vesper
Version: $VERSION
Architecture: amd64
Maintainer: abdelrahmanwesamgad <283141937+abdelrahmanwesamgad@users.noreply.github.com>
Installed-Size: $(du -sk "$D/usr" | cut -f1)
Depends: libc6 (>= 2.35), libstdc++6, libgcc-s1, libasound2 | libasound2t64, libglib2.0-bin, xdg-utils, curl
Recommends: at-spi2-core
Section: utils
Priority: optional
Homepage: https://github.com/abdelrahmanwesamgad/vesper
Description: Talk to your computer and watch it work
 A small bat that opens apps, clicks, types and draws explanations on the screen.
 The microphone is understood on this computer; an AI program that you already use plans the steps.
C
  dpkg-deb --root-owner-group -Zxz --build "$D" "$OUT/vesper_amd64.deb"
fi
ls -la "$OUT"
