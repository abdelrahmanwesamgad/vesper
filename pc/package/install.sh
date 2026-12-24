#!/bin/sh
# Installs Vesper for this user, without root. "./install.sh remove" takes it away again; its settings stay.
set -e
cd "$(dirname "$0")"
bin=$HOME/.local/bin share=${XDG_DATA_HOME:-$HOME/.local/share}
entry=$share/applications/vesper.desktop icon=$share/icons/hicolor/256x256/apps/vesper.png
if [ "$1" = remove ]; then
  rm -f "$bin/vesper" "$entry" "$icon" "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/vesper.desktop"
  rm -rf "$share/vesper/models"
  echo "Vesper is removed."
  exit
fi
mkdir -p "$bin" "$(dirname "$entry")" "$(dirname "$icon")"
cp vesper "$bin/vesper.new" && mv "$bin/vesper.new" "$bin/vesper" # also while it runs
cp icon.png "$icon"
sed "s|^Exec=.*|Exec=\"$bin/vesper\"|" vesper.desktop > "$entry"
echo "Vesper is installed. Start it from the list of your apps, or with: $bin/vesper"
case ":$PATH:" in
  *":$bin:"*) echo "In a terminal the word is: vesper" ;;
  *) echo "To type just vesper in a terminal, add $bin to your PATH (many systems do after you log in again)." ;;
esac
