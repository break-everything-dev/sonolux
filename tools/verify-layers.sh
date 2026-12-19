#!/usr/bin/env bash
# Verify "on top" and "on the desktop" with the real sonolux binary on
# headless sway (layer-shell): the default is on top of a window and lets
# clicks through; `sonolux layer desktop` moves it behind the window while it
# runs (same process, same visualization) and keeps it there across a
# reload; full-screen apps cover "on top" but not "overlay"; window
# instances refuse to move; `run --layer` works; and on X11 without a window
# manager, "on top" stays above windows mapped after it.
#
# With SCALE=2 the sway output is high-DPI (2560x1440 at scale 2, the same
# 1280x720 layout), and the visualizer must draw at the logical size: this
# machine renders in software, so `hidpi = "auto"` picks the logical size.
#
# Usage: tools/verify-layers.sh   (or SCALE=2 tools/verify-layers.sh)
# Needs: sway, grim, python3 + PIL (and Xvfb, picom, ImageMagick for the X11 part). Build first:
#   cargo build -p sonolux && cargo build -p sonolux-platform --examples
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
BIN=${SONOLUX:-$TARGET/debug/sonolux}
EX=${EXAMPLES:-$TARGET/debug/examples}
OUT=${OUT:-$(mktemp -d /tmp/sonolux-layers-XXXX)}
mkdir -p "$OUT"
PIDS=()
PASS=0
FAIL=0
WIN=996633
SCALE=${SCALE:-1}

cleanup() {
    "$BIN" quit >/dev/null 2>&1
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null; done
    sleep 0.5
    for p in "${PIDS[@]}"; do kill -9 "$p" 2>/dev/null; done
}
trap cleanup EXIT
ok() { echo "PASS  $*"; PASS=$((PASS + 1)); }
ko() { echo "FAIL  $*"; FAIL=$((FAIL + 1)); }
check() { local name=$1; shift; if "$@"; then ok "$name"; else ko "$name"; fi; }
wait_for() { local i; for i in $(seq 1 $(( $3 * 10 ))); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.1; done; return 1; }
clicks() { grep -c '^CLICK' "$OUT/logger.log" 2>/dev/null || true; }
click() { swaymsg -q seat - cursor set "$1" "$2"; swaymsg -q seat - cursor press button1; swaymsg -q seat - cursor release button1; sleep 0.3; }
field() { # field FIELD [INSTANCE]: from `sonolux status --json`
    "$BIN" status --json 2>/dev/null | python3 -c "
import json, sys
st = json.load(sys.stdin)
i = next((i for i in st['instances'] if i['name'] == '${2:-desktop}'), {})
print({'pid': st['pid'], 'layer': i.get('layer'), 'preset': i.get('preset'), 'fps': round(i.get('fps') or 0)}['$1'])" 2>/dev/null || echo -
}
until_field() { local i; for i in $(seq 1 50); do [ "$(field "$1" "${3:-desktop}")" = "$2" ] && return 0; sleep 0.2; done; return 1; }
# drawn NAME: per mille of the lower half (where the visualizer sits) that
# is not the window's own colour, from a fresh screenshot.
drawn() {
    sleep 1.5
    grim "$OUT/$1.png"
    python3 - "$OUT/$1.png" "$WIN" <<'EOF'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert('RGB')
w, h = im.size
c = int(sys.argv[2], 16)
win = (c >> 16, (c >> 8) & 255, c & 255)
raw = im.crop((0, h // 2, w, h)).tobytes()
px = [raw[i:i + 3] for i in range(0, len(raw), 3)]
other = sum(1 for p in px if max(abs(a - b) for a, b in zip(p, win)) > 6)
print(round(1000 * other / len(px)))
EOF
}
above() { local d; d=$(drawn "$1"); echo "      ($d per mille drawn over the window)"; [ "$d" -ge 5 ]; }
hidden() { local d; d=$(drawn "$1"); echo "      ($d per mille drawn over the window)"; [ "$d" -le 1 ]; }

export XDG_RUNTIME_DIR="$OUT/run"
# The usage history stays in the sandbox, not in your own.
export XDG_STATE_HOME="$OUT/state"
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
export SONOLUX_CONFIG="$OUT/config.toml"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK SONOLUX_GPU SONOLUX_SOCKET
cat >"$SONOLUX_CONFIG" <<EOF
[audio]
backend = "synthetic"
[[instance]]
name = "desktop"
anchor = "bottom"
height = "50%"
preset = "bars"
EOF
cat >"$OUT/sway.conf" <<EOF
output HEADLESS-1 resolution $((1280 * SCALE))x$((720 * SCALE)) scale $SCALE position 0,0 bg #204060 solid_color
default_border none
focus_follows_mouse no
EOF
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c "$OUT/sway.conf" >"$OUT/sway.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 50); do ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock >/dev/null 2>&1 && break; sleep 0.1; done
export SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock)
export WAYLAND_DISPLAY=$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-? | head -1)")
echo "== layers on sway: WAYLAND_DISPLAY=$WAYLAND_DISPLAY out=$OUT"

# A persistent virtual pointer gives the seat a pointer to click with.
"$EX/wl_virtual_pointer" >"$OUT/vp.log" 2>&1 &
PIDS+=($!)
wait_for "$OUT/vp.log" ready 5
# A window covering the whole screen, which logs the clicks it receives.
"$EX/wl_click_logger" "$WIN" 1280x720 >"$OUT/logger.log" 2>&1 &
PIDS+=($!)
wait_for "$OUT/logger.log" CONFIGURED 10
sleep 1

"$BIN" daemon >"$OUT/daemon.log" 2>&1 &
DAEMON=$!
PIDS+=($DAEMON)
check "default: on top" until_field layer top
if [ "$SCALE" -gt 1 ]; then
    check "high-DPI: software rendering draws at the logical size" \
        wait_for "$OUT/daemon.log" "ready, 1280x360 at scale $SCALE, drawn at the logical size" 10
fi
check "default: drawn above the window" above top
b=$(clicks); click 640 600; click 200 650; click 1000 500
check "default: clicks pass through to the window (3/3)" test $(($(clicks) - b)) -eq 3
"$BIN" status >"$OUT/status.txt"
check "status: MODE says on top" grep -q "desktop .*on top" "$OUT/status.txt"
"$BIN" layer >"$OUT/layer.txt"
check "sonolux layer: shows where it is" grep -q 'desktop: on top (layer = "top")' "$OUT/layer.txt"

"$BIN" layer desktop >"$OUT/layer-desktop.txt"
check "sonolux layer desktop: says so" grep -q "desktop: on the desktop" "$OUT/layer-desktop.txt"
check "on the desktop: applied" until_field layer bottom
check "on the desktop: hidden behind the window" hidden desktop
check "on the desktop: same process" test "$(field pid)" = "$DAEMON"
check "on the desktop: same visualization" test "$(field preset)" = bars
sed -i 's/^height = .*/height = "50%"\nopacity = 0.9/' "$SONOLUX_CONFIG"
"$BIN" reload >/dev/null
sleep 1
check "reload: the choice stays (on the desktop)" test "$(field layer)" = bottom

"$BIN" layer top >/dev/null
check "back on top" until_field layer top
check "back on top: drawn above the window" above top2

# Full-screen apps cover "on top" (it steps aside), not "overlay".
swaymsg -q '[app_id="click-logger"] fullscreen enable'
check "full screen: on top steps aside" hidden fullscreen-top
check "full screen: and stops drawing meanwhile (0 fps)" until_field fps 0
"$BIN" layer overlay >/dev/null
until_field layer overlay
check "full screen: overlay stays above it" above fullscreen-overlay
swaymsg -q '[app_id="click-logger"] fullscreen disable'
"$BIN" layer top >/dev/null

# Windows stack like windows: they cannot be moved.
"$BIN" start win --mode window >/dev/null 2>&1
until_field preset "$(field preset win)" win >/dev/null
"$BIN" layer desktop -i win >"$OUT/layer-win.txt" 2>&1
CODE=$?
check "window: refused (exit $CODE)" test "$CODE" != 0
check "window: says why" grep -q "is a window" "$OUT/layer-win.txt"
"$BIN" quit >/dev/null
wait "$DAEMON" 2>/dev/null

# --layer on run and start.
"$BIN" run --layer desktop >"$OUT/run.log" 2>&1 &
RUN=$!
PIDS+=($RUN)
check "run --layer desktop" until_field layer bottom
check "run --layer desktop: behind the window" hidden run
"$BIN" quit >/dev/null
wait "$RUN" 2>/dev/null

# X11 without a window manager (as with tiling WMs): nothing stacks an
# override-redirect window, so "on top" must raise itself again when a
# window is mapped after it.
if command -v Xvfb >/dev/null && command -v picom >/dev/null && command -v import >/dev/null; then
    (
        unset WAYLAND_DISPLAY SWAYSOCK
        export DISPLAY=:93
        Xvfb :93 -screen 0 1280x720x24 >"$OUT/xvfb.log" 2>&1 &
        XV=$!
        sleep 1
        picom --backend xrender --no-fading-openclose >"$OUT/picom.log" 2>&1 &
        PC=$!
        sleep 1
        "$BIN" daemon >"$OUT/x11-daemon.log" 2>&1 &
        D=$!
        until_field layer top >/dev/null
        sleep 2
        "$EX/x11_click_logger" 0 0 1280 720 "$WIN" >"$OUT/x11-logger.log" 2>&1 &
        L=$!
        sleep 3
        import -window root "$OUT/x11-later.png"
        d=$(python3 - "$OUT/x11-later.png" "$WIN" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert('RGB'); w, h = im.size
c = int(sys.argv[2], 16); win = (c >> 16, (c >> 8) & 255, c & 255)
raw = im.crop((0, h // 2, w, h)).tobytes()
px = [raw[i:i + 3] for i in range(0, len(raw), 3)]
print(round(1000 * sum(1 for p in px if max(abs(a - b) for a, b in zip(p, win)) > 6) / len(px)))
PY
        )
        "$BIN" quit >/dev/null
        kill "$L" "$PC" "$XV" 2>/dev/null
        wait "$D" 2>/dev/null
        echo "      ($d per mille drawn over the later window)"
        [ "${d:-0}" -ge 5 ]
    ) && ok "x11, no window manager: on top stays above a window mapped later" ||
        ko "x11, no window manager: on top stays above a window mapped later"
fi

echo "== layers: $PASS passed, $FAIL failed (logs in $OUT)"
[ "$FAIL" = 0 ]
