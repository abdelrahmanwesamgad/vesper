#!/bin/bash
# A small Linux desktop without a monitor for tests: bash tests/desktop.sh <command…>
# Xvfb is the screen, xfwm4 the window manager, at-spi lets Vesper read the windows.
set -u
export DISPLAY=:99 XDG_SESSION_TYPE=x11 XDG_CURRENT_DESKTOP=XFCE GDK_BACKEND=x11 GTK_MODULES=gail:atk-bridge LANG=C.UTF-8
unset WAYLAND_DISPLAY
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-$(mktemp -d)}
Xvfb :99 -screen 0 1280x800x24 -nolisten tcp >/dev/null 2>&1 & SCREEN=$!
for _ in $(seq 50); do xdpyinfo >/dev/null 2>&1 && break; sleep 0.1; done
dbus-run-session -- bash -c '
  gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>/dev/null
  for bus in /usr/libexec/at-spi-bus-launcher /usr/lib/at-spi2-core/at-spi-bus-launcher; do [ -x $bus ] && { $bus --launch-immediately & break; }; done
  xfwm4 --compositor=on >/dev/null 2>&1 &
  sleep 2
  "$@"' _ "$@"
CODE=$?
kill $SCREEN
exit $CODE
