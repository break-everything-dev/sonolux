#!/usr/bin/env bash
# Verify the GNOME path on headless Mutter (Wayland + XWayland): backend
# auto-selection, the XWayland desktop window's hints and empty input region,
# click-through over a native Wayland window (with a negative control, input
# injected through org.gnome.Mutter.RemoteDesktop), and native Wayland
# window / full-screen mode with keys and double-click, and the real binary
# on top of a window (a dock) and on the desktop, switched while it runs.
#
# Usage: dbus-run-session -- scripts/verify-gnome.sh
#   (or plain: it starts its own private session bus through mutter's
#   dbus-run-session wrapper below)
# Needs: mutter (>= 42), Xwayland, xprop, xwininfo, python3-xlib, a Python
#        with PyGObject (gi) for the RemoteDesktop helper.
# Build first: cargo build -p sonolux-platform --examples
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
EX=${EXAMPLES:-${CARGO_TARGET_DIR:-$ROOT/target}/debug/examples}
OUT=${OUT:-$(mktemp -d /tmp/sonolux-gnome-XXXX)}
mkdir -p "$OUT"
PIDS=()
PASS=0
FAIL=0

cleanup() { # newest first, so dbus-run-session sees mutter exit and stops its bus
    local i
    for ((i = ${#PIDS[@]} - 1; i >= 0; i--)); do kill "${PIDS[i]}" 2>/dev/null; sleep 0.3; done
    sleep 1
    for p in "${PIDS[@]}"; do kill -9 "$p" 2>/dev/null; done
    # Mutter may leave its XWayland lock files behind when killed.
    for l in "${XLOCKS[@]:-}"; do
        [ -n "$l" ] && [ -e "$l" ] && ! kill -0 "$(tr -d ' ' <"$l")" 2>/dev/null &&
            rm -f "$l" "/tmp/.X11-unix/X$(basename "$l" | tr -dc 0-9)"
    done
}
trap cleanup EXIT
ok() { echo "PASS  $*"; PASS=$((PASS + 1)); }
ko() { echo "FAIL  $*"; FAIL=$((FAIL + 1)); }
check() { local name=$1; shift; if "$@"; then ok "$name"; else ko "$name"; fi; }
wait_for() { local i; for i in $(seq 1 $(( $3 * 10 ))); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.1; done; return 1; }

# A Python with PyGObject for the RemoteDesktop helper.
PYGI=""
for py in python3 /usr/bin/python3 python3.12 python3.11; do
    if command -v "$py" >/dev/null && "$py" -c 'from gi.repository import Gio' 2>/dev/null; then PYGI=$py; break; fi
done
[ -n "$PYGI" ] || { echo "no Python with PyGObject (gi) found"; exit 2; }
cat >"$OUT/rd.py" <<'EOF'
# org.gnome.Mutter.RemoteDesktop input from ONE D-Bus connection (the
# session belongs to its creator). Commands: click:x,y dclick:x,y key:hex sleep:s
import sys, time
from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
def call(path, iface, method, args=None, out=None):
    return bus.call_sync('org.gnome.Mutter.RemoteDesktop', path, iface, method, args,
                         GLib.VariantType(out) if out else None, Gio.DBusCallFlags.NONE, -1, None)
sp = call('/org/gnome/Mutter/RemoteDesktop', 'org.gnome.Mutter.RemoteDesktop', 'CreateSession', None, '(o)')[0]
S = 'org.gnome.Mutter.RemoteDesktop.Session'
call(sp, S, 'Start'); time.sleep(0.5)
call(sp, S, 'NotifyPointerMotionRelative', GLib.Variant('(dd)', (-5000.0, -5000.0))); time.sleep(0.2)
pos = [0, 0]
def move(x, y):
    call(sp, S, 'NotifyPointerMotionRelative', GLib.Variant('(dd)', (float(x - pos[0]), float(y - pos[1]))))
    pos[:] = [x, y]; time.sleep(0.2)
def press():
    call(sp, S, 'NotifyPointerButton', GLib.Variant('(ib)', (272, True)))
    call(sp, S, 'NotifyPointerButton', GLib.Variant('(ib)', (272, False)))
for cmd in sys.argv[1:]:
    kind, _, arg = cmd.partition(':')
    if kind == 'click':
        move(*map(int, arg.split(','))); press(); time.sleep(0.4)
    elif kind == 'dclick':
        move(*map(int, arg.split(','))); press(); time.sleep(0.08); press(); time.sleep(0.4)
    elif kind == 'key':
        sym = int(arg, 16)
        call(sp, S, 'NotifyKeyboardKeysym', GLib.Variant('(ub)', (sym, True)))
        call(sp, S, 'NotifyKeyboardKeysym', GLib.Variant('(ub)', (sym, False)))
        time.sleep(0.4)
    elif kind == 'sleep':
        time.sleep(float(arg))
call(sp, S, 'Stop')
EOF
# Each injection session adds a fresh virtual keyboard whose first key can be
# lost while focus settles, so every key sequence starts with a throwaway key.
rd() { "$PYGI" "$OUT/rd.py" "$@" 2>>"$OUT/rd.err"; sleep 0.6; }
clicks() { grep -c '^CLICK' "$OUT/logger.log" 2>/dev/null || true; }

export XDG_RUNTIME_DIR="$OUT/run"
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
unset DISPLAY WAYLAND_DISPLAY
BEFORE_LOCKS=$(ls /tmp/.X*-lock 2>/dev/null)
dbus-run-session -- sh -c 'echo "$DBUS_SESSION_BUS_ADDRESS" >"$0/bus"; exec mutter --headless --wayland \
    --virtual-monitor 1280x720 --wayland-display wayland-snlx-gnome' "$OUT" >"$OUT/mutter.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 100); do [ -e "$XDG_RUNTIME_DIR/wayland-snlx-gnome" ] && break; sleep 0.1; done
sleep 2
export WAYLAND_DISPLAY=wayland-snlx-gnome DBUS_SESSION_BUS_ADDRESS=$(cat "$OUT/bus")
MP=$(pgrep -n -x mutter)
PIDS+=("$MP")
XLOCKS=()
for l in $(ls /tmp/.X*-lock 2>/dev/null); do grep -qx "$l" <<<"$BEFORE_LOCKS" || XLOCKS+=("$l"); done
# Mutter starts XWayland on demand; it exports DISPLAY to its children only.
export DISPLAY=$(tr '\0' '\n' <"/proc/$MP/environ" | sed -n 's/^DISPLAY=//p')
[ -z "$DISPLAY" ] && DISPLAY=$(pgrep -a Xwayland | grep -- "-auth $XDG_RUNTIME_DIR" | grep -o ' :[0-9]*' | head -1 | tr -d ' ')
XAUTHORITY=$(ls "$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth.* 2>/dev/null | head -1)
export XAUTHORITY
echo "== GNOME (Mutter) verification: WAYLAND_DISPLAY=$WAYLAND_DISPLAY DISPLAY=$DISPLAY out=$OUT"
"$EX/platform_info" >"$OUT/info.txt" 2>&1
sed 's/^/   /' "$OUT/info.txt"
check "detect: compositor mutter, no layer-shell, XWayland present" bash -c \
    "grep -q 'compositor: *mutter' '$OUT/info.txt' && grep -q 'layer-shell: *no' '$OUT/info.txt' && grep -q 'xwayland: *yes' '$OUT/info.txt'"
check "auto: desktop -> x11 (XWayland), window -> wayland" bash -c \
    "grep -q 'backend (desktop): *x11' '$OUT/info.txt' && grep -q 'backend (window): *wayland' '$OUT/info.txt'"

env -u DISPLAY "$EX/wl_click_logger" 996633 1280x720 >"$OUT/logger.log" 2>&1 &
PIDS+=($!)
wait_for "$OUT/logger.log" CONFIGURED 10
sleep 1

ring() {
    RUST_LOG=info,sonolux_platform=debug "$EX/ring" --fps 15 "$@" >"$OUT/$LOG.log" 2>"$OUT/$LOG.err" &
    RING=$!
    PIDS+=($RING)
    wait_for "$OUT/$LOG.log" "EVENT ready" 30 || return 1
    sleep 2
}
stop_ring() { kill "$RING" 2>/dev/null; wait "$RING" 2>/dev/null; sleep 0.5; }

LOG=desktop
ring --mode desktop --layer bottom --anchor bottom --height 35%
check "desktop surface ready through XWayland on the Wayland-named output" bash -c \
    "grep -q 'backend=WinitX11' '$OUT/desktop.err' && grep -q 'ready id=.* size=1280x252 .*output=Meta-0' '$OUT/desktop.log'"
WID=$(xwininfo -root -tree | awk '/"Sonolux \(demo\)"/ {print $1; exit}')
xprop -id "$WID" >"$OUT/xprop.txt" 2>&1
check "managed by Mutter (WM_STATE Normal), DESKTOP type, ARGB" bash -c \
    "grep -q 'window state: Normal' '$OUT/xprop.txt' && grep -q '_NET_WM_WINDOW_TYPE_DESKTOP' '$OUT/xprop.txt' && xwininfo -id $WID | grep -q 'Depth: 32'"
check "below, sticky, skip taskbar/pager, never focused" bash -c \
    "grep -q 'STATE_BELOW' '$OUT/xprop.txt' && grep -q 'STATE_STICKY' '$OUT/xprop.txt' && grep -q 'SKIP_TASKBAR' '$OUT/xprop.txt' && grep -q 'SKIP_PAGER' '$OUT/xprop.txt' && grep -q 'input focus: False' '$OUT/xprop.txt'"
check "empty X11 input region" python3 - "$WID" <<'EOF'
import sys
from Xlib import display
from Xlib.ext import shape
w = display.Display().create_resource_object('window', int(sys.argv[1], 16))
sys.exit(0 if len(w.shape_get_rectangles(shape.SK.Input).rectangles) == 0 else 1)
EOF
stop_ring

LOG=top
ring --mode desktop --layer top --anchor bottom --height 35%
TWID=$(xwininfo -root -tree | awk '/"Sonolux \(demo\)"/ {print $1; exit}')
xprop -id "$TWID" >"$OUT/xprop-top.txt" 2>&1
# Mutter keeps DESKTOP-type windows at the very bottom whatever their state:
# "on top" needs a dock (above normal windows, below full-screen ones).
check "top layer: DOCK type, above, never focused" bash -c \
    "grep -q '_NET_WM_WINDOW_TYPE_DOCK' '$OUT/xprop-top.txt' && grep -q 'STATE_ABOVE' '$OUT/xprop-top.txt' && grep -q 'input focus: False' '$OUT/xprop-top.txt'"
b=$(clicks); rd click:300,300; a=$(clicks)
check "sanity: injected click outside the overlay reaches the Wayland window" test $((a - b)) -eq 1
b=$(clicks); rd click:300,600 click:700,650 click:900,560; a=$(clicks)
check "click-through: 3/3 clicks through the XWayland overlay reach the Wayland window" test $((a - b)) -eq 3
stop_ring
LOG=noclick
ring --mode desktop --layer top --anchor bottom --height 35% --no-click-through
b=$(clicks); rd click:300,600 click:700,650; a=$(clicks)
check "control: without click-through the overlay takes the clicks" test $((a - b)) -eq 0
stop_ring

# The real binary: on top by default (a dock above the window), on the
# desktop on request (a desktop window at the bottom), switched while it runs.
SONOLUX=${SONOLUX:-${CARGO_TARGET_DIR:-$ROOT/target}/debug/sonolux}
if [ -x "$SONOLUX" ]; then
    cat >"$OUT/sonolux.toml" <<EOF
[audio]
backend = "synthetic"
[[instance]]
name = "desktop"
anchor = "bottom"
height = "35%"
preset = "bars"
EOF
    export SONOLUX_SOCKET="$OUT/sonolux.sock" SONOLUX_CONFIG="$OUT/sonolux.toml"
    "$SONOLUX" daemon >"$OUT/sonolux.log" 2>&1 &
    PIDS+=($!)
    swid() { xwininfo -root -tree | awk '/"Sonolux \(desktop\)"/ {print $1; exit}'; }
    has_type() { # TYPE STATE: wait for the visualizer's window to have them
        local i w
        for i in $(seq 1 50); do
            w=$(swid)
            [ -n "$w" ] && xprop -id "$w" _NET_WM_WINDOW_TYPE 2>/dev/null | grep -q "$1" &&
                xprop -id "$w" _NET_WM_STATE 2>/dev/null | grep -q "$2" && return 0
            sleep 0.2
        done
        return 1
    }
    check "sonolux: on top by default (dock, above)" has_type _NET_WM_WINDOW_TYPE_DOCK STATE_ABOVE
    sleep 2
    b=$(clicks); rd click:300,600 click:700,650 click:900,560; a=$(clicks)
    check "sonolux on top: 3/3 clicks reach the window under it" test $((a - b)) -eq 3
    "$SONOLUX" layer desktop >/dev/null
    check "sonolux layer desktop: a desktop window, below" has_type _NET_WM_WINDOW_TYPE_DESKTOP STATE_BELOW
    "$SONOLUX" layer top >/dev/null
    check "sonolux layer top: a dock again" has_type _NET_WM_WINDOW_TYPE_DOCK STATE_ABOVE
    "$SONOLUX" quit >/dev/null
    unset SONOLUX_SOCKET SONOLUX_CONFIG
fi

LOG=window
ring --mode window
check "window mode runs native Wayland (winit)" bash -c \
    "grep -q 'backend=WinitWayland' '$OUT/window.err' && grep -q 'ready id=.*mode=Window' '$OUT/window.log'"
rd click:640,360 sleep:1 key:20 key:66 sleep:2
check "key F toggles full-screen" bash -c "grep -q 'key=F$' '$OUT/window.log' && grep -q 'fullscreen=true' '$OUT/window.log'"
rd dclick:640,360 sleep:1.5
check "double-click leaves full-screen" grep -q 'fullscreen=false' "$OUT/window.log"
rd key:20 key:ffc8 sleep:1.5 key:ff1b sleep:1.5 key:37 key:71 sleep:1.5
check "F11 / Escape / digit / Q" bash -c \
    "grep -q 'key=F11' '$OUT/window.log' && grep -q 'key=Escape' '$OUT/window.log' && grep -q 'key=Digit(7)' '$OUT/window.log' && grep -q 'EVENT exit' '$OUT/window.log'"

echo "== GNOME (Mutter): $PASS passed, $FAIL failed (artifacts in $OUT)"
[ "$FAIL" -eq 0 ]
