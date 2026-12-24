#!/bin/bash
# A small Linux desktop without a monitor for tests: bash tests/desktop.sh <command…>
# Xvfb is the screen, xfwm4 the window manager, at-spi lets Vesper read the windows.
set -u
export DISPLAY=:99 XDG_SESSION_TYPE=x11 XDG_CURRENT_DESKTOP=${DESK:-XFCE} GDK_BACKEND=x11 GTK_MODULES=gail:atk-bridge LANG=C.UTF-8
unset WAYLAND_DISPLAY
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-$(mktemp -d)}
export XDG_CONFIG_HOME=$(mktemp -d) # what an app remembers from the last test must not matter
Xvfb :99 -screen 0 1280x800x24 -nolisten tcp >/dev/null 2>&1 & SCREEN=$!
for _ in $(seq 50); do xdpyinfo >/dev/null 2>&1 && break; sleep 0.1; done
dbus-run-session -- bash -c '
  gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>/dev/null
  for bus in /usr/libexec/at-spi-bus-launcher /usr/lib/at-spi2-core/at-spi-bus-launcher; do [ -x $bus ] && { $bus --launch-immediately & break; }; done
  # a window that comes before the window manager never gets the keyboard; now and then xfwm4 hangs at its start
  for _ in 1 2; do
    ${WM:-xfwm4 --compositor=on} > "${WM_LOG:-/dev/null}" 2>&1 & MANAGER=$!
    for _ in $(seq 150); do xprop -root _NET_SUPPORTING_WM_CHECK 2>/dev/null | grep -q "window id" && break 2; sleep 0.1; done
    echo "no window manager after 15 s"; kill $MANAGER
  done
  sleep ${WM_START:-1}
  "$@"' _ "$@"
CODE=$?
kill $SCREEN
exit $CODE
