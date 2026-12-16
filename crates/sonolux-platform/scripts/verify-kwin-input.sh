#!/usr/bin/env bash
# Verify click-through on KWin Wayland with real pointer input.
#
# KWin's virtual backend has no input devices and ordinary clients may not use
# fake-input, so this runs KWin *nested* in an Xvfb window (its windowed X11
# backend) and clicks into that window with xdotool. KWin turns those X11
# events into genuine wl_pointer events for its Wayland clients.
#
# A full-output test window logs every click it receives. Overlays are put on
# the `top` layer above it; with click-through on, clicks must reach the window,
# and with click-through off (negative control) the overlay must take them.
# Both the platform's `ring` example and the real `sonolux` binary are tested,
# and the default `bottom` layer must stay hidden under the window.
#
# Usage: scripts/verify-kwin-input.sh
# Needs: kwin_wayland (Plasma 5.27+), Xvfb, xdotool, xwininfo, ImageMagick
#        (`import`, `convert`), dbus-run-session.
# Build first: cargo build -p sonolux-platform --examples && cargo build -p sonolux
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
EX=${EXAMPLES:-$TARGET/debug/examples}
SONOLUX=${SONOLUX:-$TARGET/debug/sonolux}
OUT=${OUT:-$(mktemp -d /tmp/sonolux-kwin-input-XXXX)}
mkdir -p "$OUT"
PIDS=()
PASS=0
FAIL=0
XDISP=:$((RANDOM % 400 + 300))
SOCK=wayland-snlx-kwin-input-$$

cleanup() { # newest first, so dbus-run-session sees its child exit and stops its bus
    local i
    for ((i = ${#PIDS[@]} - 1; i >= 0; i--)); do kill "${PIDS[i]}" 2>/dev/null; sleep 0.3; done
    [ -n "${KWIN:-}" ] && pkill -f "$KWIN --x11-display $XDISP" 2>/dev/null
    sleep 1
    for p in "${PIDS[@]}"; do kill -9 "$p" 2>/dev/null; done
}
trap cleanup EXIT
ok() { echo "PASS  $*"; PASS=$((PASS + 1)); }
ko() { echo "FAIL  $*"; FAIL=$((FAIL + 1)); }
expect() { # name got want
    if [ "$2" = "$3" ]; then ok "$1 (got $2)"; else ko "$1 (expected $3, got $2)"; fi
}

export XDG_RUNTIME_DIR="$OUT/run"
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
export LIBGL_ALWAYS_SOFTWARE=${LIBGL_ALWAYS_SOFTWARE:-1}
unset WAYLAND_DISPLAY

Xvfb "$XDISP" -screen 0 1400x900x24 -nolisten tcp >"$OUT/xvfb.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 50); do DISPLAY=$XDISP xdpyinfo >/dev/null 2>&1 && break; sleep 0.1; done

# Some distributions give kwin_wayland a file capability (cap_sys_resource)
# that a container may refuse to honour; a plain copy runs without it.
KWIN=$(command -v kwin_wayland)
if ! "$KWIN" --help >/dev/null 2>&1; then
    mkdir -p "$OUT/bin" && cp "$KWIN" "$OUT/bin/kwin_wayland" && KWIN="$OUT/bin/kwin_wayland"
fi
DISPLAY=$XDISP dbus-run-session -- "$KWIN" --x11-display "$XDISP" --width 1280 --height 720 \
    --socket "$SOCK" >"$OUT/kwin.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 200); do [ -e "$XDG_RUNTIME_DIR/$SOCK" ] && break; sleep 0.1; done
[ -e "$XDG_RUNTIME_DIR/$SOCK" ] || { echo "KWin did not start; see $OUT/kwin.log"; exit 1; }
sleep 2
WID=$(DISPLAY=$XDISP xwininfo -root -tree | grep -i '"KDE Wayland Compositor' | awk '{print $1}' | head -1)
[ -n "$WID" ] || { echo "KWin's X11 window not found"; exit 1; }
export WAYLAND_DISPLAY=$SOCK
echo "== KWin Wayland input verification: KWin nested on $XDISP (window $WID), out=$OUT"

# Wayland clients are started with `env -u DISPLAY` (no X fallback) directly,
# not through a shell function, so $! is the client's own PID.
env -u DISPLAY "$EX/wl_click_logger" 996633 1280x720 >"$OUT/logger.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 100); do grep -q CONFIGURED "$OUT/logger.log" 2>/dev/null && break; sleep 0.1; done
sleep 2

clicks() { grep -c '^CLICK' "$OUT/logger.log" 2>/dev/null || true; }
click() { # move away first so every click comes with fresh pointer motion
    DISPLAY=$XDISP xdotool mousemove --window "$WID" 3 3 sleep 0.2 mousemove --window "$WID" "$1" "$2" sleep 0.3 click 1
    sleep 0.8
}
shot() { DISPLAY=$XDISP import -window root "$OUT/$1.png" 2>/dev/null; }
pixel() { convert "$OUT/$1.png" -format "%[hex:p{$2,$3}]" info: 2>/dev/null | cut -c1-6; }
stop() { kill "$1" 2>/dev/null; wait "$1" 2>/dev/null; sleep 1; }

b=$(clicks); click 640 300; click 300 600
expect "sanity: clicks reach the test window" $(($(clicks) - b)) 2

env -u DISPLAY "$EX/ring" --mode desktop --layer top --anchor bottom --height 50% >"$OUT/ring-ct.log" 2>&1 &
R=$!; PIDS+=($R); sleep 4
b=$(clicks); click 640 600; click 200 650; click 1000 500
expect "ring, top layer, click-through on: clicks reach the window below" $(($(clicks) - b)) 3
stop $R

env -u DISPLAY "$EX/ring" --mode desktop --layer top --anchor bottom --height 50% --no-click-through \
    >"$OUT/ring-noct.log" 2>&1 &
R=$!; PIDS+=($R); sleep 4
b=$(clicks); click 640 600; click 200 650
expect "control: click-through off, the overlay takes the clicks" $(($(clicks) - b)) 0
b=$(clicks); click 640 150
expect "control: clicks outside the overlay still reach the window" $(($(clicks) - b)) 1
stop $R

config() { # name layer click_through
    cat >"$OUT/$1.toml" <<EOF
[audio]
backend = "synthetic"
[[instance]]
name = "$1"
mode = "desktop"
layer = "$2"
anchor = "bottom"
height = "50%"
preset = "bars"
click_through = $3
EOF
}
run_sonolux() { # name
    SONOLUX_SOCKET="$OUT/$1.sock" env -u DISPLAY "$SONOLUX" run --config "$OUT/$1.toml" >"$OUT/$1.log" 2>&1 &
    R=$!; PIDS+=($R); sleep 8
}

config top-ct top true
run_sonolux top-ct
shot top-ct
b=$(clicks); click 640 600; click 200 650; click 1000 500
expect "sonolux (bars), top layer, click-through on: clicks reach the window" $(($(clicks) - b)) 3
stop $R

config top-noct top false
run_sonolux top-noct
b=$(clicks); click 640 600; click 200 650
expect "sonolux control: click-through off, the overlay takes the clicks" $(($(clicks) - b)) 0
stop $R

config bottom bottom true
run_sonolux bottom
shot bottom
expect "sonolux bottom layer (on the desktop) stays hidden under the window" "$(pixel bottom 640 600)" 996633
# share of the overlay area (bottom half) that is not the window's own colour
drawn=$(convert "$OUT/top-ct.png" -crop 1280x360+0+360 +repage -fuzz 3% -fill black -opaque '#996633' \
    -fill white +opaque black -format '%[fx:round(mean*1000)]' info: 2>/dev/null)
[ "${drawn:-0}" -ge 5 ] && ok "sonolux top layer is drawn above the window (${drawn} per mille of the area)" ||
    ko "sonolux top layer is drawn above the window (${drawn:-0} per mille of the area)"
stop $R

echo "== KWin Wayland input: $PASS passed, $FAIL failed (artifacts in $OUT)"
[ "$FAIL" -eq 0 ]
