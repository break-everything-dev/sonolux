#!/usr/bin/env bash
# CPU time per frame of the real daemon on a headless sway output, for one
# desktop instance that fills the screen.
#
#   tools/measure-cpu.sh PRESET [key = value lines for [render] ...]
#
# Environment: SIZE (default 3840x2160), SCALE (default 2), LAYER (bottom,
# top or overlay; default bottom), GPU (software or auto; default software),
# SECS (measuring time, default 10), SONOLUX (the binary; default the
# release build).
#
# Prints the surface size, the frame rate, the cores busy and the CPU time
# per frame (all threads: with software rendering, Mesa's drawing threads
# too). The frame rate is often CPU-bound here, so compare per-frame times.
# Needs sway; nothing outside a temporary directory is touched.
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
BIN=${SONOLUX:-$TARGET/release/sonolux}
PRESET=${1:?usage: tools/measure-cpu.sh PRESET [render settings ...]}
shift
OUT=$(mktemp -d "${TMPDIR:-/tmp}/sonolux-measure.XXXXXX")
mkdir -p "$OUT/run" "$OUT/home"
chmod 700 "$OUT/run"
export XDG_RUNTIME_DIR="$OUT/run" HOME="$OUT/home" XDG_CONFIG_HOME="$OUT/home/.config"
export XDG_CACHE_HOME="$OUT/home/.cache" XDG_STATE_HOME="$OUT/home/.local/state"
export SONOLUX_CONFIG="$OUT/config.toml"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK SONOLUX_SOCKET SONOLUX_GPU SONOLUX_USAGE_FILE
{
    echo '[audio]'
    echo 'backend = "synthetic"'
    echo '[render]'
    echo "gpu = \"${GPU:-software}\""
    for line in "$@"; do echo "$line"; done
    echo '[[instance]]'
    echo 'name = "measure"'
    echo 'mode = "desktop"'
    echo 'anchor = "fill"'
    echo "layer = \"${LAYER:-bottom}\""
    echo "preset = \"$PRESET\""
} >"$SONOLUX_CONFIG"
printf 'output HEADLESS-1 resolution %s scale %s\n' "${SIZE:-3840x2160}" "${SCALE:-2}" >"$OUT/sway.conf"

cleanup() {
    [ -n "${DAEMON:-}" ] && kill "$DAEMON" 2>/dev/null
    [ -n "${SWAY:-}" ] && kill "$SWAY" 2>/dev/null
    wait 2>/dev/null
    rm -rf "$OUT"
}
trap cleanup EXIT

WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c "$OUT/sway.conf" >"$OUT/sway.log" 2>&1 &
SWAY=$!
for _ in $(seq 1 50); do
    ls "$XDG_RUNTIME_DIR"/wayland-? >/dev/null 2>&1 && break
    sleep 0.1
done
WAYLAND_DISPLAY=$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-? | head -1)")
export WAYLAND_DISPLAY
"$BIN" daemon >"$OUT/daemon.log" 2>&1 &
DAEMON=$!
sleep 6
HZ=$(getconf CLK_TCK)
ticks() { awk '{print $14 + $15}' "/proc/$DAEMON/stat"; }
fps() { "$BIN" status --json 2>/dev/null | python3 -c 'import json,sys; print(json.load(sys.stdin)["instances"][0]["fps"])'; }
t0=$(ticks); s0=$(date +%s.%N)
samples=""
for _ in 1 2 3 4; do
    sleep "$(python3 -c "print(${SECS:-10} / 4)")"
    samples="$samples $(fps)"
done
t1=$(ticks); s1=$(date +%s.%N)
surface=$(grep -o 'ready, [0-9x]* at scale [0-9]*' "$OUT/daemon.log" | head -1 | sed 's/^ready, //')
python3 - "$PRESET" "$surface" "$t0" "$t1" "$s0" "$s1" "$HZ" $samples <<'PY'
import sys
preset, surface, t0, t1, s0, s1, hz, *fps = sys.argv[1:]
cpu = (float(t1) - float(t0)) / float(hz)
wall = float(s1) - float(s0)
fps = sum(float(f) for f in fps) / max(len(fps), 1)
per_frame = cpu / max(fps * wall, 1e-9) * 1000
print(f"{preset:<14} {surface:<22} {fps:5.1f} fps  {cpu / wall:4.2f} cores  {per_frame:6.1f} ms CPU per frame")
PY
