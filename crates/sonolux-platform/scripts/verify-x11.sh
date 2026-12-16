#!/usr/bin/env bash
# Verify X11 desktop mode on a headless X server: transparency, stacking,
# EWMH hints, stickiness, click-through (with a negative control), the
# "top" layer, full-screen occlusion reporting and, optionally, window /
# full-screen mode (keys, double-click).
#
# Usage: scripts/verify-x11.sh [openbox|kwin|mutter|xfwm4|i3|none] [display-number]
# Needs: Xvfb, xdotool, xprop, xwininfo, xsetroot, wmctrl, import (ImageMagick),
#        python3 + PIL + python3-xlib, picom (for openbox/none), the WM under test.
# Build first: cargo build -p sonolux-platform --examples
set -u
WM=${1:-openbox}
DNUM=${2:-$(( (RANDOM % 500) + 300 ))}
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
EX=${EXAMPLES:-${CARGO_TARGET_DIR:-$ROOT/target}/debug/examples}
OUT=${OUT:-$(mktemp -d /tmp/sonolux-x11-XXXX)}
mkdir -p "$OUT"
export DISPLAY=:$DNUM
BG=204060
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
bg() { "$@" & PIDS+=($!); }

wait_for() { # file pattern timeout
    local i
    for i in $(seq 1 $(( $3 * 10 ))); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.1; done
    return 1
}

pixel() { # png x y -> "r g b"
    python3 -c "from PIL import Image; im=Image.open('$1').convert('RGB'); print(*im.getpixel(($2,$3)))"
}

near() { # "r g b" hexcolour [tolerance]
    python3 -c "
r,g,b=map(int,'$1'.split()); c=int('$2',16); t=${3:-4}
print(abs(r-(c>>16))<=t and abs(g-((c>>8)&255))<=t and abs(b-(c&255))<=t)" | grep -q True
}

not_near() { ! near "$@"; }

echo "== X11 verification: WM=$WM DISPLAY=$DISPLAY out=$OUT"
[ -e "/tmp/.X$DNUM-lock" ] && { echo "display :$DNUM is taken"; exit 2; }
bg Xvfb ":$DNUM" -screen 0 1280x720x24 +extension COMPOSITE -nolisten tcp
for _ in $(seq 1 50); do [ -e "/tmp/.X11-unix/X$DNUM" ] && break; sleep 0.1; done
xsetroot -solid "#$BG"
# Compositors paint the root from _XROOTPMAP_ID, which xsetroot does not set.
python3 - "$BG" <<'EOF2'
import sys
from Xlib import display, X, Xatom
d = display.Display(); s = d.screen(); root = s.root
c = int(sys.argv[1], 16)
pm = root.create_pixmap(s.width_in_pixels, s.height_in_pixels, s.root_depth)
gc = pm.create_gc(foreground=c)
pm.fill_rectangle(gc, 0, 0, s.width_in_pixels, s.height_in_pixels)
for name in ('_XROOTPMAP_ID', 'ESETROOT_PMAP_ID'):
    root.change_property(d.intern_atom(name), Xatom.PIXMAP, 32, [pm.id])
root.change_attributes(background_pixmap=pm)
root.clear_area()
d.set_close_down_mode(X.RetainPermanent)
d.sync()
EOF2

case $WM in
    openbox) bg openbox --sm-disable; sleep 1; bg picom --backend xrender --no-fading-openclose ;;
    kwin) bg env QT_QPA_PLATFORM=xcb KWIN_COMPOSE=O kwin_x11 --replace ;;
    mutter) bg mutter --x11 --replace --sm-disable ;;
    xfwm4) bg xfwm4 --compositor=on --sm-client-disable; sleep 1 ;;
    i3)
        printf '# i3 config file (v4)\nfont pango:monospace 8\nfor_window [title="^click-logger$"] floating enable, move position 600 380\n' >"$OUT/i3.conf"
        bg i3 -c "$OUT/i3.conf"; sleep 1; bg picom --backend xrender --no-fading-openclose ;;
    none) bg picom --backend xrender --no-fading-openclose ;;
    *) echo "unknown WM $WM"; exit 2 ;;
esac >"$OUT/wm.log" 2>&1
# Wait for the WM (and its compositor) to be up.
for _ in $(seq 1 40); do
    info=$("$EX/platform_info" 2>/dev/null)
    if [ "$WM" = none ] || grep -q 'X11 WM: *[^ -]' <<<"$info"; then
        grep -q 'X11 compositing: *yes' <<<"$info" && break
    fi
    sleep 0.5
done
sleep 1
echo "-- detected:"
"$EX/platform_info" | sed 's/^/   /'

# The "desktop" (like a file manager's icon window) and a normal window.
# Tiling WMs and no WM: the root window (with its pixmap) is the desktop.
case $WM in none | i3) DESKTOP_WIN=0 ;; *) DESKTOP_WIN=1 ;; esac
if [ "$DESKTOP_WIN" = 1 ]; then
    bg "$EX/x11_click_logger" 0 0 1280 720 "$BG" desktop >"$OUT/desk.log"
fi
# The normal window overlaps the ring (centre 640,594, radius ~80 px).
bg "$EX/x11_click_logger" 600 380 500 260 996633 >"$OUT/normal.log"
sleep 1.5

ring() { # extra args...; log name in $LOG
    RUST_LOG=info,sonolux_platform=debug "$EX/ring" --mode desktop --layer bottom --anchor bottom --height 35% --fps 30 "$@" \
        >"$OUT/$LOG.log" 2>"$OUT/$LOG.err" &
    RING=$!
    PIDS+=($RING)
    wait_for "$OUT/$LOG.log" "EVENT ready" 20 || return 1
    sleep 2
}
stop_ring() { kill "$RING" 2>/dev/null; wait "$RING" 2>/dev/null; sleep 0.5; }
overlay_id() { xwininfo -root -tree | awk '/"Sonolux \(demo\)"/ {print $1; exit}'; }
clicks() { grep -c '^CLICK' "$1" 2>/dev/null || true; }

# ---------------------------------------------------------------- bottom layer
LOG=bottom
if ring; then ok "overlay maps (bottom layer)"; else ko "overlay maps (bottom layer)"; tail "$OUT/$LOG.err"; fi
WID=$(overlay_id)
echo "   overlay window: $WID"
import -window root "$OUT/bottom.png"
# Overlay: y 468..720; ring centred at (640, 594), radius ~80 px.
check "transparent pixels show the background" near "$(pixel "$OUT/bottom.png" 100 600)" $BG
check "ring pixels are drawn" not_near "$(pixel "$OUT/bottom.png" 552 594)" $BG 10
python3 - "$OUT/bottom.png" $BG <<'EOF' && ok "ring blends translucently with the background" || ko "ring blends translucently with the background"
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert('RGB'); bg = int(sys.argv[2], 16)
bgc = (bg >> 16, (bg >> 8) & 255, bg & 255)
row = [im.getpixel((x, 594)) for x in range(470, 600)]
# Soft glow: many distinct colours between background and ring, and the
# faintest ones are close to the background (blended), not to black
# (which is what an uncomposited premultiplied buffer shows).
partial = sorted({p for p in row if p != bgc}, key=lambda p: sum(abs(a - b) for a, b in zip(p, bgc)))
faint = partial[:8]
ok = len(partial) > 10 and all(sum(abs(a - b) for a, b in zip(p, bgc)) <= 24 for p in faint)
sys.exit(0 if ok else 1)
EOF
if [ "$WM" = i3 ]; then
    check "i3: override-redirect, lowered below the floating window" near "$(pixel "$OUT/bottom.png" 640 516)" 996633 2
fi
if [ "$DESKTOP_WIN" = 1 ]; then
    check "normal window stays above the overlay (ring hidden under it)" near "$(pixel "$OUT/bottom.png" 640 516)" 996633 2
    STATE=$(xprop -id "$WID" _NET_WM_STATE)
    echo "   $STATE"
    check "_NET_WM_STATE has SKIP_TASKBAR (no taskbar entry)" grep -q SKIP_TASKBAR <<<"$STATE"
    check "_NET_WM_STATE has SKIP_PAGER" grep -q SKIP_PAGER <<<"$STATE"
    TYPE=$(xprop -id "$WID" _NET_WM_WINDOW_TYPE)
    echo "   $TYPE"
    if grep -q DESKTOP <<<"$TYPE"; then
        ok "desktop-type window (stacked in the desktop layer by the WM)"
    else
        check "_NET_WM_STATE has BELOW" grep -q _NET_WM_STATE_BELOW <<<"$STATE"
    fi
    DESK=$(xprop -id "$WID" _NET_WM_DESKTOP)
    echo "   $DESK"
    check "sticky (_NET_WM_DESKTOP = all, or STICKY state)" \
        bash -c "grep -q 4294967295 <<<'$DESK' || grep -q STICKY <<<'$STATE'"
    check "WM_HINTS input = False (never focused)" bash -c "xprop -id $WID WM_HINTS | grep -q 'input focus: False'"
    if [ "$(wmctrl -d 2>/dev/null | wc -l)" -gt 1 ]; then
        wmctrl -s 1; sleep 1
        check "still viewable on another workspace" bash -c "xwininfo -id $WID | grep -q IsViewable"
        wmctrl -s 0; sleep 0.5
    else
        echo "SKIP  workspace switch (WM has a single workspace)"
    fi
    # Click-through: clicks on the overlay (ring, glow and empty parts) must
    # reach the desktop window below it.
    before=$(clicks "$OUT/desk.log")
    for p in "552 594" "300 600" "450 700" "1200 700"; do xdotool mousemove $p click 1; sleep 0.3; done
    sleep 0.5
    after=$(clicks "$OUT/desk.log")
    check "click-through: 4/4 clicks reached the desktop window ($((after - before)))" test $((after - before)) -eq 4
    # Occlusion: a full-screen active window on the same monitor.
    wmctrl -F -r click-logger -b add,fullscreen
    wmctrl -F -a click-logger
    sleep 1.5
    check "occlusion reported for a full-screen app" grep -q "occluded=true" "$OUT/$LOG.log"
    wmctrl -F -r click-logger -b remove,fullscreen
    sleep 1.5
    check "occlusion cleared when it leaves full-screen" grep -q "occluded=false" "$OUT/$LOG.log"
fi
stop_ring

# ------------------------------------------------------- negative control
if [ "$DESKTOP_WIN" = 1 ]; then
    LOG=noclick
    ring --no-click-through
    before=$(clicks "$OUT/desk.log")
    for p in "300 600" "1000 700"; do xdotool mousemove $p click 1; sleep 0.3; done
    sleep 0.5
    after=$(clicks "$OUT/desk.log")
    check "control: without click-through the overlay blocks clicks ($((after - before)) got through)" \
        test $((after - before)) -eq 0
    stop_ring
fi

# ------------------------------------------------------------------ top layer
LOG=top
ring --layer top --anchor right --width 700 --height full
import -window root "$OUT/top.png"
# Overlay x 580..1280 over the normal window (600..1100 x 380..640).
python3 - "$OUT/top.png" <<'EOF' && ok "top layer: ring drawn above the normal window" || ko "top layer: ring drawn above the normal window"
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert('RGB')
row = [im.getpixel((x, 500)) for x in range(600, 1100)]
sys.exit(0 if sum(1 for p in row if p != (153, 102, 51)) > 30 else 1)
EOF
before=$(clicks "$OUT/normal.log")
for p in "760 450" "930 500" "1050 600"; do xdotool mousemove $p click 1; sleep 0.3; done
sleep 0.5
after=$(clicks "$OUT/normal.log")
check "top layer click-through: 3/3 clicks reached the normal window ($((after - before)))" test $((after - before)) -eq 3
stop_ring
if [ "$WM" = none ]; then
    LOG=orbottom
    ring
    import -window root "$OUT/orbottom.png"
    check "override-redirect: lowered below the normal window" near "$(pixel "$OUT/orbottom.png" 640 516)" 996633 2
    check "override-redirect without a WM" bash -c "xwininfo -id $(overlay_id) | grep -q 'Override Redirect State: yes'"
    stop_ring
fi

# --------------------------------------------------------------------- idle
LOG=idle
ring --idle-after 2
sleep 3
t0=$(awk '{print $14+$15}' "/proc/$RING/stat"); sleep 10; t1=$(awk '{print $14+$15}' "/proc/$RING/stat")
echo "   idle: $((t1 - t0)) CPU ticks in 10 s"
check "idle: <= 0.5 % CPU while idle" test $((t1 - t0)) -le 5
check "idle: idle_tick called at the poll rate" grep -q 'idle_tick n=5' "$OUT/idle.log"
stop_ring

# ------------------------------------------------------- window / full-screen
cursor_visible() { # 0 when the cursor image under the pointer has any opaque pixel
    python3 - <<'EOF2'
import sys
from Xlib import display
from Xlib.ext import xfixes  # noqa: F401 (registers the extension)
d = display.Display()
d.xfixes_query_version()
img = d.xfixes_get_cursor_image(d.screen().root)
sys.exit(0 if any((p >> 24) & 0xFF for p in img.cursor_image) else 1)
EOF2
}
cursor_hidden() { ! cursor_visible; }
if [ "$WM" != none ]; then
    LOG=window
    RUST_LOG=info "$EX/ring" --mode window --fps 20 >"$OUT/window.log" 2>"$OUT/window.err" &
    RING=$!; PIDS+=($RING)
    wait_for "$OUT/window.log" "EVENT ready" 20
    sleep 1.5
    if [ "$WM" = i3 ]; then
        check "window mode (tiled by i3)" grep -q "ready id=.*mode=Window transparent=false" "$OUT/window.log"
    else
        check "window mode: 960x540 window" grep -q "ready id=.* size=960x540 .*mode=Window transparent=false" "$OUT/window.log"
    fi
    W=$(xdotool search --name 'Sonolux \(demo\)' | head -1)
    xdotool windowactivate --sync "$W" 2>/dev/null; sleep 0.5
    xdotool key f; sleep 1.5
    check "key F delivered" grep -q "key=F$" "$OUT/window.log"
    check "F toggles full-screen (1280x720)" bash -c "grep -q 'fullscreen=true' '$OUT/window.log' && grep -q 'resized id=.* size=1280x720' '$OUT/window.log'"
    xdotool mousemove 640 360; sleep 0.3; xdotool mousemove 650 370; sleep 0.5
    check "pointer visible after motion in full-screen" cursor_visible
    sleep 2.6
    check "pointer hidden after 2 s without motion" cursor_hidden
    xdotool mousemove 600 300; sleep 0.5
    check "pointer shown again on motion" cursor_visible
    xdotool click --repeat 2 --delay 80 1; sleep 1.5
    check "double-click leaves full-screen" grep -q "fullscreen=false" "$OUT/window.log"
    xdotool key F11; sleep 1.5
    check "F11 enters full-screen" bash -c "[ \$(grep -c 'fullscreen=true' '$OUT/window.log') -ge 2 ]"
    xdotool key Escape; sleep 1.5
    check "Escape leaves full-screen" bash -c "[ \$(grep -c 'fullscreen=false' '$OUT/window.log') -ge 2 ]"
    xdotool key 7 q; sleep 1.5
    check "digit key delivered" grep -q "key=Digit(7)" "$OUT/window.log"
    check "Q quits cleanly (surface closed, loop exited)" bash -c "grep -q 'EVENT closed' '$OUT/window.log' && grep -q 'EVENT exit' '$OUT/window.log'"
    LOG=fullscreen
    RUST_LOG=info "$EX/ring" --mode fullscreen --fps 20 --seconds 4 >"$OUT/fullscreen.log" 2>"$OUT/fullscreen.err"
    check "full-screen mode covers the output" bash -c "grep -qE '(ready|resized) id=.* size=1280x720' '$OUT/fullscreen.log'"
fi

echo "== $WM: $PASS passed, $FAIL failed (artifacts in $OUT)"
[ "$FAIL" -eq 0 ]
