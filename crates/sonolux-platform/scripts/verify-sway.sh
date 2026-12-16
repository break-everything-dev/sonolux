#!/usr/bin/env bash
# Verify the layer-shell backend on headless sway (wlroots): layer surface
# protocol state, transparency, stacking, click-through (with a negative
# control), window / full-screen modes, keys, double-click, pointer
# auto-hide, output hotplug, idle CPU, and the X11 backend's RandR hotplug
# handling through sway's Xwayland.
#
# Usage: scripts/verify-sway.sh
# Needs: sway (with Xwayland), swaybg, grim, wtype, python3 + PIL.
# Build first: cargo build -p sonolux-platform --examples
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
EX=${EXAMPLES:-${CARGO_TARGET_DIR:-$ROOT/target}/debug/examples}
OUT=${OUT:-$(mktemp -d /tmp/sonolux-sway-XXXX)}
mkdir -p "$OUT"
PIDS=()
PASS=0
FAIL=0

cleanup() {
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null; done
    sleep 0.5
    for p in "${PIDS[@]}"; do kill -9 "$p" 2>/dev/null; done
}
trap cleanup EXIT
ok() { echo "PASS  $*"; PASS=$((PASS + 1)); }
ko() { echo "FAIL  $*"; FAIL=$((FAIL + 1)); }
check() { local name=$1; shift; if "$@"; then ok "$name"; else ko "$name"; fi; }
wait_for() { local i; for i in $(seq 1 $(( $3 * 10 ))); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.1; done; return 1; }
pixel() { python3 -c "from PIL import Image; im=Image.open('$1').convert('RGB'); print(*im.getpixel(($2,$3)))"; }
near() {
    python3 -c "
r,g,b=map(int,'$1'.split()); c=int('$2',16); t=${3:-4}
print(abs(r-(c>>16))<=t and abs(g-((c>>8)&255))<=t and abs(b-(c&255))<=t)" | grep -q True
}
not_near() { ! near "$@"; }
clicks() { grep -c '^CLICK' "$1" 2>/dev/null || true; }
click() { swaymsg -q seat - cursor set "$1" "$2"; swaymsg -q seat - cursor press button1; swaymsg -q seat - cursor release button1; sleep 0.3; }

# Private runtime dir: our own WAYLAND_DISPLAY and IPC socket.
export XDG_RUNTIME_DIR="$OUT/run"
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK
BG=204060
cat >"$OUT/sway.conf" <<EOF
output HEADLESS-1 resolution 1280x720 position 0,0 bg #$BG solid_color
default_border none
focus_follows_mouse no
xwayland force
for_window [app_id="click-logger"] floating enable, resize set 600 260, move position 600 380
EOF
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c "$OUT/sway.conf" >"$OUT/sway.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 50); do ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock >/dev/null 2>&1 && break; sleep 0.1; done
export SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock)
export WAYLAND_DISPLAY=$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-* | grep -v lock | head -1)")
echo "== sway verification: WAYLAND_DISPLAY=$WAYLAND_DISPLAY out=$OUT"
"$EX/platform_info" | sed 's/^/   /'

# A persistent virtual pointer gives the seat a pointer capability.
"$EX/wl_virtual_pointer" >"$OUT/vp.log" 2>&1 &
PIDS+=($!)
wait_for "$OUT/vp.log" ready 5
"$EX/wl_click_logger" 996633 >"$OUT/logger.log" 2>&1 &
PIDS+=($!)
wait_for "$OUT/logger.log" CONFIGURED 10
sleep 1

ring() { # args...; log name in $LOG
    RUST_LOG=info,sonolux_platform=debug "$EX/ring" --fps 30 "$@" >"$OUT/$LOG.log" 2>"$OUT/$LOG.err" &
    RING=$!
    PIDS+=($RING)
    wait_for "$OUT/$LOG.log" "EVENT ready" 20 || return 1
    sleep 2
}
stop_ring() { kill "$RING" 2>/dev/null; wait "$RING" 2>/dev/null; sleep 0.5; }

# ----------------------------------------------------------- bottom layer
LOG=bottom
WAYLAND_DEBUG=1 ring --mode desktop --layer bottom --anchor bottom --height 35%
check "layer surface ready on HEADLESS-1 (1280x252)" grep -q "ready id=.* size=1280x252 .*output=HEADLESS-1" "$OUT/bottom.log"
check "protocol: layer = bottom (1), anchored bottom|left|right" \
    grep -qE 'get_layer_surface\(.*, 1, "sonolux-demo"\)' "$OUT/bottom.err"
check "protocol: anchor 14, exclusive zone 0, keyboard none" bash -c \
    "grep -q 'set_anchor(14)' '$OUT/bottom.err' && grep -q 'set_exclusive_zone(0)' '$OUT/bottom.err' && grep -q 'set_keyboard_interactivity(0)' '$OUT/bottom.err'"
check "protocol: empty input region (created, no rectangles added)" bash -c \
    "grep -q 'set_input_region(wl_region' '$OUT/bottom.err' && ! grep -q 'wl_region@[0-9]*\.add' '$OUT/bottom.err'"
check "protocol: configure received and acked" bash -c \
    "grep -q 'zwlr_layer_surface_v1@[0-9]*\.configure' '$OUT/bottom.err' && grep -q 'ack_configure' '$OUT/bottom.err'"
check "frames paced by wl_surface.frame callbacks" bash -c "[ \$(grep -c 'wl_callback@[0-9]*\.done' '$OUT/bottom.err') -gt 20 ]"
grim "$OUT/bottom.png"
check "transparent pixels show the background" near "$(pixel "$OUT/bottom.png" 100 600)" $BG
check "ring pixels are drawn" not_near "$(pixel "$OUT/bottom.png" 552 594)" $BG 10
check "bottom layer stays below windows (ring hidden under the toplevel)" near "$(pixel "$OUT/bottom.png" 640 516)" 996633 2
stop_ring

# --------------------------------------------- top layer + click-through
LOG=top
ring --mode desktop --layer top --anchor bottom --height 35%
grim "$OUT/top.png"
check "top layer: ring drawn above the toplevel" not_near "$(pixel "$OUT/top.png" 640 516)" 996633 10
before=$(clicks "$OUT/logger.log")
click 900 550; click 640 600; click 700 500
sleep 0.5
check "click-through: 3/3 clicks reached the toplevel under the overlay" test $(( $(clicks "$OUT/logger.log") - before )) -eq 3
stop_ring
LOG=noclick
ring --mode desktop --layer top --anchor bottom --height 35% --no-click-through
before=$(clicks "$OUT/logger.log")
click 900 550; click 640 600
sleep 0.5
check "control: without click-through the overlay takes the clicks" test $(( $(clicks "$OUT/logger.log") - before )) -eq 0
stop_ring

# --------------------------------------------------- window / full-screen
LOG=window
WAYLAND_DEBUG=1 ring --mode window
check "window mode: toplevel ready" grep -q "ready id=.*mode=Window transparent=false" "$OUT/window.log"
check "server-side decorations negotiated" grep -q 'zxdg_toplevel_decoration_v1@[0-9]*\.configure(2)' "$OUT/window.err"
swaymsg -q seat - cursor set 300 300
wtype -s 1200 f; sleep 1.5
check "key F delivered and toggles full-screen" bash -c "grep -q 'key=F$' '$OUT/window.log' && grep -q 'fullscreen=true' '$OUT/window.log'"
swaymsg -q seat - cursor set 310 310; sleep 2.8
check "pointer hidden after 2 s without motion (set_cursor nil)" grep -q 'wl_pointer@[0-9]*\.set_cursor([0-9]*, nil' "$OUT/window.err"
wtype -s 1200 -k Escape; sleep 1.5
check "Escape leaves full-screen" grep -q 'fullscreen=false' "$OUT/window.log"
swaymsg -q seat - cursor set 320 320
for _ in 1 2; do swaymsg -q seat - cursor press button1; swaymsg -q seat - cursor release button1; done
sleep 1.5
check "double-click enters full-screen" bash -c "[ \$(grep -c 'fullscreen=true' '$OUT/window.log') -ge 2 ]"
wtype -s 1200 -k F11; sleep 1.5
check "F11 toggles back to window" bash -c "[ \$(grep -c 'fullscreen=false' '$OUT/window.log') -ge 2 ]"
wtype -s 1200 7; sleep 1.3
check "digit key delivered" grep -q 'key=Digit(7)' "$OUT/window.log"
wtype -s 1200 q; sleep 1.5
check "Q quits cleanly" bash -c "grep -q 'EVENT closed' '$OUT/window.log' && grep -q 'EVENT exit' '$OUT/window.log'"
LOG=fullscreen
RUST_LOG=info "$EX/ring" --mode fullscreen --fps 20 --seconds 3 >"$OUT/fullscreen.log" 2>"$OUT/fullscreen.err"
check "full-screen mode covers the output from the first frame" grep -q 'ready id=.* size=1280x720 ' "$OUT/fullscreen.log"

# ------------------------------------------------------------------ hotplug
LOG=hotplug
ring --mode desktop --layer bottom --anchor bottom --height 35% --fps 15
swaymsg -q create_output; sleep 3
check "hotplug: new output reported and covered" bash -c \
    "grep -q 'EVENT outputs HEADLESS-1,HEADLESS-2' '$OUT/hotplug.log' && grep -q 'ready id=.*output=HEADLESS-2' '$OUT/hotplug.log'"
swaymsg -q output HEADLESS-2 unplug; sleep 3
check "hotplug: surface on the removed output closed" bash -c \
    "grep -q 'EVENT closed' '$OUT/hotplug.log' && grep -v 'EVENT fps' '$OUT/hotplug.log' | tail -3 | grep -q 'EVENT outputs HEADLESS-1$'"
stop_ring

# ---------------------------------- X11 backend: RandR hotplug via Xwayland
XDISP=$(tr '\0' '\n' <"/proc/$(pgrep -n -x sway)/environ" 2>/dev/null | sed -n 's/^DISPLAY=//p')
[ -z "$XDISP" ] && XDISP=$(pgrep -a Xwayland | grep -- '-wm ' | grep -o ' :[0-9]*' | tail -1 | tr -d ' ')
if [ -n "$XDISP" ]; then
    LOG=x11hotplug
    DISPLAY=$XDISP ring --backend x11 --mode desktop --layer bottom --anchor bottom --height 35% --fps 15
    check "X11 backend on Xwayland: desktop window on HEADLESS-1" grep -q 'ready id=.*output=HEADLESS-1' "$OUT/x11hotplug.log"
    swaymsg -q create_output; sleep 0.5
    out2=$(swaymsg -t get_outputs | python3 -c "import json,sys; print([o['name'] for o in json.load(sys.stdin)][-1])")
    swaymsg -q output "$out2" mode 1024x600 position 1280 0; sleep 3
    check "X11 RandR: added monitor reported and covered" grep -q "ready id=.*output=$out2" "$OUT/x11hotplug.log"
    check "X11 RandR: window follows the monitor's new mode (1024x210)" grep -q 'resized id=.* size=1024x210' "$OUT/x11hotplug.log"
    swaymsg -q output "$out2" unplug; sleep 3
    check "X11 RandR: surface on the removed monitor closed" bash -c \
        "grep -q 'EVENT closed' '$OUT/x11hotplug.log' && grep -v 'EVENT fps' '$OUT/x11hotplug.log' | tail -2 | grep -q 'EVENT outputs HEADLESS-1$'"
    stop_ring
else
    echo "SKIP  X11 RandR hotplug (no Xwayland)"
fi

# --------------------------------------------------------------------- idle
LOG=idle
ring --mode desktop --layer bottom --anchor bottom --height 35% --idle-after 2
sleep 3
P=$RING
t0=$(awk '{print $14+$15}' "/proc/$P/stat"); sleep 10; t1=$(awk '{print $14+$15}' "/proc/$P/stat")
echo "   idle: $((t1 - t0)) CPU ticks in 10 s; $(grep VmRSS "/proc/$P/status")"
check "idle: <= 0.5 % CPU while idle (idle_tick polling only)" test $((t1 - t0)) -le 5
check "idle: idle_tick called at the poll rate" grep -q 'idle_tick n=5' "$OUT/idle.log"
stop_ring

echo "== sway: $PASS passed, $FAIL failed (artifacts in $OUT)"
[ "$FAIL" -eq 0 ]
