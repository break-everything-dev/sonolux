#!/usr/bin/env bash
# Verify the layer-shell backend on a virtual KWin Wayland session at the
# protocol level (WAYLAND_DEBUG): layer surface on the right output and layer,
# configure received and acked, empty input region, no keyboard, frame
# callback pacing; plus window and full-screen toplevels with server-side
# decorations. Click-through with real pointer input is verified separately
# by scripts/verify-kwin-input.sh (KWin nested in Xvfb, clicks via xdotool).
#
# The layer namespace is `desktop` under the windows and `dock` above them on
# KWin 6 (so Show Desktop, Dim Inactive and the Slide effect leave Sonolux
# alone) and `sonolux-<instance>` on KWin 5.27; see wayland/namespace.rs.
#
# Usage: [KWIN=/path/to/kwin_wayland] scripts/verify-kwin-wayland.sh
# KWIN may be a wrapper script, to test another KWin build.
# Needs: kwin_wayland (Plasma 5.27+), dbus-run-session.
# Build first: cargo build -p sonolux-platform --examples
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
EX=${EXAMPLES:-${CARGO_TARGET_DIR:-$ROOT/target}/debug/examples}
OUT=${OUT:-$(mktemp -d /tmp/sonolux-kwin-XXXX)}
mkdir -p "$OUT"
PIDS=()
PASS=0
FAIL=0

cleanup() { # newest first, so dbus-run-session sees its child exit and stops its bus
    local i
    for ((i = ${#PIDS[@]} - 1; i >= 0; i--)); do kill "${PIDS[i]}" 2>/dev/null; sleep 0.3; done
    sleep 1
    for p in "${PIDS[@]}"; do kill -9 "$p" 2>/dev/null; done
}
trap cleanup EXIT
ok() { echo "PASS  $*"; PASS=$((PASS + 1)); }
ko() { echo "FAIL  $*"; FAIL=$((FAIL + 1)); }
check() { local name=$1; shift; if "$@"; then ok "$name"; else ko "$name"; fi; }

export XDG_RUNTIME_DIR="$OUT/run"
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
unset DISPLAY WAYLAND_DISPLAY
# Some distributions give kwin_wayland a file capability (cap_sys_resource)
# that containers refuse to exec; a copy without it runs fine.
KWIN=${KWIN:-$(command -v kwin_wayland)}
if ! "$KWIN" --help >/dev/null 2>&1; then
    mkdir -p "$OUT/bin" && cp "$KWIN" "$OUT/bin/kwin_wayland" && KWIN="$OUT/bin/kwin_wayland"
fi
KWIN_MAJOR=$("$KWIN" --version 2>/dev/null | sed -n 's/^kwin \([0-9]*\)\..*/\1/p' | head -n 1)
if [ "${KWIN_MAJOR:-6}" -ge 6 ]; then NS=desktop NS_TOP=dock; else NS=sonolux-demo NS_TOP=sonolux-demo; fi
dbus-run-session -- "$KWIN" --virtual --width 1280 --height 720 --socket wayland-snlx-kwin >"$OUT/kwin.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 150); do [ -e "$XDG_RUNTIME_DIR/wayland-snlx-kwin" ] && break; sleep 0.1; done
sleep 2
PIDS+=($(pgrep -n -f -- "--virtual --width 1280 --height 720 --socket wayland-snlx-kwin"))
export WAYLAND_DISPLAY=wayland-snlx-kwin
echo "== KWin ${KWIN_MAJOR:-?} Wayland verification: WAYLAND_DISPLAY=$WAYLAND_DISPLAY out=$OUT"
"$EX/platform_info" >"$OUT/info.txt" 2>&1
sed 's/^/   /' "$OUT/info.txt"
check "detect: compositor kwin_wayland with layer-shell and xdg-decoration" bash -c \
    "grep -q 'compositor: *kwin_wayland' '$OUT/info.txt' && grep -q 'layer-shell: *yes' '$OUT/info.txt' && grep -q 'xdg-decoration: *yes' '$OUT/info.txt'"

run_ring() { # log args...
    local log=$1; shift
    WAYLAND_DEBUG=1 RUST_LOG=info timeout 15 "$EX/ring" --fps 15 --seconds 5 "$@" >"$OUT/$log.log" 2>"$OUT/$log.err"
}
run_ring desktop --mode desktop --layer bottom --anchor bottom --height 35%
check "desktop surface ready (1280x252 on Virtual-0)" grep -q 'ready id=.* size=1280x252 .*output=Virtual-0' "$OUT/desktop.log"
check "layer bottom (1) bound to the output, anchor 14, namespace $NS" bash -c \
    "grep -qE 'get_layer_surface\(.*wl_output@[0-9]+, 1, \"$NS\"\)' '$OUT/desktop.err' && grep -q 'set_anchor(14)' '$OUT/desktop.err'"
check "keyboard interactivity none, exclusive zone 0" bash -c \
    "grep -q 'set_keyboard_interactivity(0)' '$OUT/desktop.err' && grep -q 'set_exclusive_zone(0)' '$OUT/desktop.err'"
check "empty input region" bash -c \
    "grep -q 'set_input_region(wl_region' '$OUT/desktop.err' && ! grep -q 'wl_region@[0-9]*\.add' '$OUT/desktop.err'"
check "configure received (1280x252) and acked" bash -c \
    "grep -q 'zwlr_layer_surface_v1@[0-9]*\.configure([0-9]*, 1280, 252)' '$OUT/desktop.err' && grep -q 'ack_configure' '$OUT/desktop.err'"
check "frames paced by frame callbacks (>= 30 in 5 s)" bash -c \
    "[ \$(grep -c 'wl_surface@[0-9]*\.frame(' '$OUT/desktop.err') -ge 30 ]"
check "clean exit" grep -q 'EVENT exit' "$OUT/desktop.log"
run_ring top --mode desktop --layer top --anchor bottom --height 35% --seconds 2
check "layer top (2), namespace $NS_TOP, keeps clear of panels (exclusive zone 0)" bash -c \
    "grep -qE 'get_layer_surface\(.*wl_output@[0-9]+, 2, \"$NS_TOP\"\)' '$OUT/top.err' && grep -q 'set_exclusive_zone(0)' '$OUT/top.err'"
run_ring overlay --mode desktop --layer overlay --anchor fill --seconds 2
check "layer overlay (3), namespace $NS_TOP, covers panels (exclusive zone -1)" bash -c \
    "grep -qE 'get_layer_surface\(.*wl_output@[0-9]+, 3, \"$NS_TOP\"\)' '$OUT/overlay.err' && grep -q 'set_exclusive_zone(-1)' '$OUT/overlay.err'"

run_ring window --mode window
check "window: toplevel ready, server-side decorations granted" bash -c \
    "grep -q 'ready id=.*mode=Window' '$OUT/window.log' && grep -q 'zxdg_toplevel_decoration_v1@[0-9]*\.configure(2)' '$OUT/window.err'"
run_ring fullscreen --mode fullscreen
check "full-screen: ready at 1280x720 in full-screen mode" bash -c \
    "grep -q 'ready id=.* size=1280x720 .*mode=Fullscreen' '$OUT/fullscreen.log' && grep -q 'set_fullscreen(wl_output' '$OUT/fullscreen.err'"

echo "== KWin Wayland: $PASS passed, $FAIL failed (artifacts in $OUT)"
[ "$FAIL" -eq 0 ]
