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
# A full-screen window must cover the `top` layer (it steps aside) but not
# the `overlay` layer.
#
# A stand-in taskbar checks that `top` keeps clear of panels and `overlay`
# covers them. Then KWin's "Show Desktop" (Meta+D) is toggled with a stand-in desktop
# behind the window: the window must go and Sonolux must stay visible, on
# the top layer and on the desktop layer. Last, a switch between virtual
# desktops is filmed: Sonolux on the desktop layer must stay under the window
# sliding in (KWin's Slide effect draws docks above everything).
#
# Usage: [KWIN=/path/to/kwin_wayland] scripts/verify-kwin-input.sh
# KWIN may be a wrapper script, to test another KWin build.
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
    pkill -f -- "--x11-display $XDISP" 2>/dev/null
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
KWIN=${KWIN:-$(command -v kwin_wayland)}
if ! "$KWIN" --help >/dev/null 2>&1; then
    mkdir -p "$OUT/bin" && cp "$KWIN" "$OUT/bin/kwin_wayland" && KWIN="$OUT/bin/kwin_wayland"
fi
KWIN_MAJOR=$("$KWIN" --version 2>/dev/null | sed -n 's/^kwin \([0-9]*\)\..*/\1/p' | head -n 1)
# A private KWin configuration that matches a common desktop: two virtual
# desktops, the Slide effect (KWin's default) and Dim Inactive. KWin turns
# animations off on a software renderer, which would hide the Slide effect,
# so they are forced on.
export XDG_CONFIG_HOME="$OUT/config"
mkdir -p "$XDG_CONFIG_HOME"
cat >"$XDG_CONFIG_HOME/kwinrc" <<'EOF'
[Desktops]
Number=2
Rows=1

[Plugins]
slideEnabled=true
diminactiveEnabled=true
EOF
export KWIN_EFFECTS_FORCE_ANIMATIONS=1
# KWin's session bus is kept in $OUT/bus, for scripting Show Desktop below.
DISPLAY=$XDISP dbus-run-session -- sh -c 'echo "$DBUS_SESSION_BUS_ADDRESS" >"$0"; exec "$@"' "$OUT/bus" \
    "$KWIN" --x11-display "$XDISP" --width 1280 --height 720 --socket "$SOCK" >"$OUT/kwin.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 200); do [ -e "$XDG_RUNTIME_DIR/$SOCK" ] && break; sleep 0.1; done
[ -e "$XDG_RUNTIME_DIR/$SOCK" ] || { echo "KWin did not start; see $OUT/kwin.log"; exit 1; }
sleep 2
WID=$(DISPLAY=$XDISP xwininfo -root -tree | grep -i '"KDE Wayland Compositor' | awk '{print $1}' | head -1)
[ -n "$WID" ] || { echo "KWin's X11 window not found"; exit 1; }
export WAYLAND_DISPLAY=$SOCK
echo "== KWin Wayland input verification: KWin ${KWIN_MAJOR:-?} nested on $XDISP (window $WID), out=$OUT"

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
pixel() { convert "$OUT/$1.png" -format "%[hex:p{$2,$3}]" info: 2>/dev/null | cut -c1-6 | tr 'A-F' 'a-f'; }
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
# drawn SHOT COLOUR: per mille of the overlay area (bottom half) that is not COLOUR.
drawn() {
    convert "$OUT/$1.png" -crop 1280x360+0+360 +repage -fuzz 3% -fill black -opaque "#$2" \
        -fill white +opaque black -format '%[fx:round(mean*1000)]' info: 2>/dev/null
}
d=$(drawn top-ct 996633)
[ "${d:-0}" -ge 5 ] && ok "sonolux top layer is drawn above the window (${d} per mille of the area)" ||
    ko "sonolux top layer is drawn above the window (${d:-0} per mille of the area)"
stop $R

# fullscreen_check LAYER: Sonolux on LAYER, then a full-screen window.
fullscreen_check() {
    config "fs-$1" "$1" true
    run_sonolux "fs-$1"
    env -u DISPLAY "$EX/wl_click_logger" 336699 title=fullscreen fullscreen >"$OUT/fs-$1-window.log" 2>&1 &
    local W=$!
    PIDS+=($W)
    sleep 3
    shot "fs-$1"
    d=$(drawn "fs-$1" 336699)
    if [ "$1" = top ]; then
        [ "${d:-0}" -lt 5 ] && ok "full screen: the top layer steps aside (${d} per mille of sonolux shows)" ||
            ko "full screen: the top layer steps aside (${d:-0} per mille of sonolux shows)"
    else
        [ "${d:-0}" -ge 5 ] && ok "full screen: the overlay layer stays above it (${d} per mille of the area)" ||
            ko "full screen: the overlay layer stays above it (${d:-0} per mille of the area)"
    fi
    stop $W
    stop $R
}
fullscreen_check top
fullscreen_check overlay

# ------------------------------------------------------------- Show Desktop
# kwin_script JS: run JS as a KWin script (its print() lines go to kwin.log).
kwin_script() {
    local js="$OUT/kwin-script-$RANDOM.js" name id bus
    bus=$(cat "$OUT/bus" 2>/dev/null) && [ -n "$bus" ] || return 1
    name="snlx-script-$RANDOM"
    echo "$1" >"$js"
    id=$(DBUS_SESSION_BUS_ADDRESS=$bus dbus-send --session --print-reply --dest=org.kde.KWin \
        /Scripting org.kde.kwin.Scripting.loadScript string:"$js" string:"$name" 2>/dev/null | awk '/int32/ {print $2}')
    [ -n "$id" ] || return 1
    # The script's object is /Scripting/Script<id> on KWin 6 and /<id> on KWin 5.
    DBUS_SESSION_BUS_ADDRESS=$bus dbus-send --session --print-reply --dest=org.kde.KWin \
        "/Scripting/Script$id" org.kde.kwin.Script.run >/dev/null 2>&1 ||
        DBUS_SESSION_BUS_ADDRESS=$bus dbus-send --session --print-reply --dest=org.kde.KWin \
            "/$id" org.kde.kwin.Script.run >/dev/null 2>&1 || return 1
    sleep 0.3
    DBUS_SESSION_BUS_ADDRESS=$bus dbus-send --session --dest=org.kde.KWin \
        /Scripting org.kde.kwin.Scripting.unloadScript string:"$name" >/dev/null 2>&1
    return 0
}
# toggle_show_desktop: what Meta+D runs (workspace.slotToggleShowDesktop).
# KWin's D-Bus showDesktop(true) is undone as soon as the calling client
# leaves the bus, so a one-shot dbus-send cannot hold it.
toggle_show_desktop() { kwin_script 'workspace.slotToggleShowDesktop();'; }

# A stand-in desktop behind the window: a background-layer surface that KWin
# types as the desktop (namespace "desktop") and that takes focus on demand,
# as plasmashell's does. KWin gives Show Desktop up when it cannot focus one.
DESK=2e4057
env -u DISPLAY "$EX/wl_click_logger" $DESK title=desktop background >"$OUT/desktop.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 50); do grep -q CONFIGURED "$OUT/desktop.log" 2>/dev/null && break; sleep 0.1; done
sleep 1

# show_desktop_check LAYER: Sonolux on LAYER; Show Desktop on, then off.
show_desktop_check() {
    config "sd-$1" "$1" true
    run_sonolux "sd-$1"
    if ! toggle_show_desktop; then
        echo "SKIP  $1: KWin's Show Desktop could not be scripted"
        stop $R
        return
    fi
    sleep 1.5
    shot "sd-$1-on"
    expect "Show Desktop ($1): the window is out of the way" "$(pixel "sd-$1-on" 640 150)" $DESK
    # KWin focuses the topmost desktop window for Show Desktop; Sonolux takes
    # no focus, and Show Desktop must hold all the same.
    sleep 4
    shot "sd-$1-later"
    expect "Show Desktop ($1): still in effect 5 s later" "$(pixel "sd-$1-later" 640 150)" $DESK
    d=$(drawn "sd-$1-on" $DESK)
    if [ "${KWIN_MAJOR:-6}" -lt 6 ] && [ "$1" = bottom ]; then
        # KWin 5 raises the desktop over windows (and the bottom layer)
        # instead of hiding them, as Plasma on X11 does.
        echo "SKIP  Show Desktop ($1): KWin 5 raises the desktop over the desktop layer (known; ${d:-0} per mille drawn)"
    else
        [ "${d:-0}" -ge 5 ] && ok "Show Desktop ($1): sonolux stays visible (${d} per mille of the area)" ||
            ko "Show Desktop ($1): sonolux stays visible (${d:-0} per mille of the area)"
    fi
    toggle_show_desktop
    sleep 1.5
    shot "sd-$1-off"
    expect "Show Desktop off ($1): the window is back" "$(pixel "sd-$1-off" 640 150)" 996633
    stop $R
}
show_desktop_check top
show_desktop_check bottom

# ------------------------------------------------------------------- panels
# A stand-in taskbar reserves the bottom 48 px. On top, Sonolux keeps clear
# of it, as windows do; above everything (overlay, for full-screen films) it
# reaches the bottom edge and draws over it.
env -u DISPLAY "$EX/wl_click_logger" 202020 1280x48 title=dock panel >"$OUT/panel.log" 2>&1 &
P=$!
PIDS+=($P)
sleep 2
# panel_drawn SHOT: per mille of the panel's rows that are not the panel.
panel_drawn() {
    convert "$OUT/$1.png" -crop 1280x48+0+672 +repage -fuzz 3% -fill black -opaque "#202020" \
        -fill white +opaque black -format '%[fx:round(mean*1000)]' info: 2>/dev/null
}
for layer in top overlay; do
    config "panel-$layer" "$layer" true
    run_sonolux "panel-$layer"
    shot "panel-$layer"
    d=$(panel_drawn "panel-$layer")
    if [ "$layer" = top ]; then
        [ "${d:-999}" -le 2 ] && ok "panel: on top, sonolux keeps clear of the taskbar (${d} per mille over it)" ||
            ko "panel: on top, sonolux keeps clear of the taskbar (${d:-?} per mille over it)"
    else
        [ "${d:-0}" -ge 20 ] && ok "panel: overlay reaches the bottom edge, over the taskbar (${d} per mille)" ||
            ko "panel: overlay reaches the bottom edge, over the taskbar (${d:-0} per mille)"
    fi
    stop $R
done
stop $P

# -------------------------------------------------------- switching desktops
# KWin's Slide effect (on by default) animates a desktop switch and draws
# docks above every window while it plays: Sonolux on the desktop layer must
# not be one, or it flashes over the windows of the desktop sliding in. Film
# the switch back to the window's desktop and look for Sonolux over it.
if [ "${KWIN_MAJOR:-6}" -ge 6 ]; then
    JS_TWO='if (workspace.desktops.length < 2) workspace.createDesktop(1, "Two");'
    js_go() { echo "workspace.currentDesktop = workspace.desktops[$1];"; }
else
    JS_TWO='if (workspace.desktops < 2) workspace.desktops = 2;'
    js_go() { echo "workspace.currentDesktop = $(($1 + 1));"; }
fi
# over_window GLOB: frames with the window in view, and the most of Sonolux
# (per mille) seen inside the window's columns, below its title.
over_window() {
    python3 - "$1" <<'EOF'
import glob, sys
import numpy as np
from PIL import Image
win = np.array([0x99, 0x66, 0x33])
frames, worst = 0, 0.0
for f in sorted(glob.glob(sys.argv[1])):
    a = np.asarray(Image.open(f).convert("RGB")).astype(int)
    cols = (np.abs(a[60:320] - win).max(axis=2) <= 12).mean(axis=0) > 0.95
    if cols.sum() < 40:
        continue
    frames += 1
    # Rows above 660: KWin 5 keeps the window shrunk by the stand-in
    # taskbar (above) even after it has gone.
    worst = max(worst, (np.abs(a[380:660][:, cols] - win).max(axis=2) > 12).mean())
print(frames, round(worst * 1000))
EOF
}
desktop_switch_check() { # layer
    config "ds-$1" "$1" true
    run_sonolux "ds-$1"
    kwin_script "$(js_go 1)"
    # The pointer is left at the top edge, out of the area measured.
    DISPLAY=$XDISP xdotool mousemove --window "$WID" 640 2
    sleep 2
    ffmpeg -loglevel error -f x11grab -framerate 30 -video_size 1280x720 -i "$XDISP" -t 1.5 "$OUT/ds-$1-%03d.png" &
    local F=$!
    sleep 0.3
    kwin_script "$(js_go 0)"
    wait $F
    read -r n worst <<<"$(over_window "$OUT/ds-$1-*.png")"
    if [ "${n:-0}" -lt 3 ]; then
        ko "desktop switch ($1): the window sliding in was filmed (${n:-0} frames)"
    elif [ "$1" = bottom ]; then
        [ "${worst:-999}" -le 1 ] && ok "desktop switch ($1): sonolux stays under the window sliding in ($n frames, ${worst} per mille over it)" ||
            ko "desktop switch ($1): sonolux stays under the window sliding in ($n frames, ${worst} per mille over it)"
    else
        [ "${worst:-0}" -ge 5 ] && ok "desktop switch ($1): sonolux stays above the window ($n frames)" ||
            ko "desktop switch ($1): sonolux stays above the window ($n frames, ${worst:-0} per mille over it)"
    fi
    stop $R
}
if command -v ffmpeg >/dev/null && kwin_script "$JS_TWO"; then
    sleep 1
    desktop_switch_check bottom
    desktop_switch_check top
    # The window types KWin gave the layer surfaces (from a script's print()).
    kwin_script 'for (const w of workspace.stackingOrder) print("SNLX-WIN", w.resourceClass, w.caption, "dock=" + w.dock, "desktop=" + w.desktopWindow, "normal=" + w.normalWindow);' || true
else
    echo "SKIP  desktop switching (needs ffmpeg and KWin scripting)"
fi

echo "== KWin Wayland input: $PASS passed, $FAIL failed (artifacts in $OUT)"
[ "$FAIL" -eq 0 ]
