#!/bin/bash
# starts the desktop named in $1, for tests/desktop.sh
case $1 in
  cinnamon) exec cinnamon --replace ;;
  gnome) gsettings set org.gnome.shell welcome-dialog-last-shown-version 99; (sleep 9; xdotool key Escape) & exec gnome-shell --x11 --replace ;; # it starts in its overview
  mate) (sleep 3; exec mate-panel --replace) & exec marco --composite --replace ;;
  plasma) (sleep 3; exec plasmashell --replace) & exec kwin_x11 --replace ;;
esac
