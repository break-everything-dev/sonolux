#!/usr/bin/env bash
# PipeWire audio capture, end to end, on a private PipeWire server: `doctor`
# finds the server and the monitor source, the daemon captures what plays
# through a virtual sink, and the levels follow the sound.
#
# Needs: pipewire, wireplumber, dbus-daemon, pw-cli, pw-play, pw-link, wpctl,
# sox and sway (a headless display for the wallpaper stream).
# Build first: cargo build -p sonolux --example pw_video_dump (and the binary)
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
BIN=${SONOLUX:-$TARGET/debug/sonolux}
DUMP=${DUMP:-$TARGET/debug/examples/pw_video_dump}
OUT=${OUT:-$(mktemp -d /tmp/sonolux-pw-audio-XXXX)}
mkdir -p "$OUT"
PIDS=()
PASS=0
FAIL=0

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
# levels FILE: the highest energy meter (0-10 blocks) in 3 seconds of events.
levels() {
    timeout 3 "$BIN" events --levels >"$OUT/$1" 2>&1
    python3 - "$OUT/$1" <<'EOF'
import re, sys
best = 0
for line in open(sys.argv[1], encoding="utf-8"):
    m = re.search(r"energy (\S+)", line)
    if m:
        best = max(best, m.group(1).count("\u2588"))
print(best)
EOF
}

export XDG_RUNTIME_DIR="$OUT/run"
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
export SONOLUX_CONFIG="$OUT/config.toml"
export HOME="$OUT/home" XDG_DATA_HOME="$OUT/home/.local/share" XDG_CACHE_HOME="$OUT/home/.cache" XDG_STATE_HOME="$OUT/home/.local/state"
mkdir -p "$HOME"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK SONOLUX_SOCKET PULSE_SERVER
cat >"$SONOLUX_CONFIG" <<EOF
[audio]
backend = "pipewire"
EOF

dbus-daemon --session --address="unix:path=$XDG_RUNTIME_DIR/bus" --nofork --nopidfile >/dev/null 2>&1 &
PIDS+=($!)
export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
sleep 0.3
# WirePlumber links the capture stream; its Bluetooth part needs logind.
cp -r /usr/share/wireplumber "$OUT/wireplumber"
rm -f "$OUT/wireplumber/bluetooth.lua.d/90-enable-all.lua"
# start_pipewire N: PipeWire, WirePlumber and a virtual speaker to play into
# (Sonolux captures its monitor); prints the speaker's id.
start_pipewire() {
    pipewire >"$OUT/pipewire$1.log" 2>&1 &
    PW=$!
    PIDS+=($PW)
    sleep 0.5
    WIREPLUMBER_CONFIG_DIR="$OUT/wireplumber" wireplumber >"$OUT/wireplumber$1.log" 2>&1 &
    WP=$!
    PIDS+=($WP)
    sleep 1
    pw-cli create-node adapter '{ factory.name=support.null-audio-sink node.name=sonolux-test-sink media.class=Audio/Sink object.linger=true audio.position=[ FL FR ] }' >"$OUT/sink$1.txt" 2>&1
    SINK=""
    for _ in $(seq 1 30); do
        SINK=$(pw-cli ls Node 2>/dev/null | awk '/^[[:space:]]*id /{id=$2} /node.name = "sonolux-test-sink"/{sub(",","",id); print id}')
        [ -n "$SINK" ] && break
        sleep 0.1
    done
    [ -n "$SINK" ] && wpctl set-default "$SINK" >/dev/null 2>&1
}
# watch: watch the wallpaper stream (as Plasma does) so that it draws at
# full rate rather than once a second.
watch() {
    NODE=$("$BIN" status 2>/dev/null | sed -n 's/^wall .*pipewire node \([0-9]*\).*/\1/p')
    [ -n "$NODE" ] || return 1
    timeout 25 "$DUMP" "$NODE" 20 "$OUT/frame.png" >"$OUT/watch.txt" 2>&1 &
    PIDS+=($!)
}
start_pipewire ""
check "setup: a virtual speaker" test -n "$SINK"

# A drum (a noise burst) and a chord, two beats a second, for 30 seconds.
sox -n -r 48000 -c 2 "$OUT/beat.wav" synth 0.15 pinknoise fade 0 0.15 0.12 pad 0 0.35 \
    repeat 59 >/dev/null 2>&1
sox -n -r 48000 -c 2 "$OUT/chord.wav" synth 30 sine 220 sine 277 sine 330 vol 0.3 >/dev/null 2>&1
sox -m "$OUT/beat.wav" "$OUT/chord.wav" "$OUT/song.wav" >/dev/null 2>&1
check "setup: a test song" test -s "$OUT/song.wav"

"$BIN" doctor >"$OUT/doctor.txt" 2>&1
check "doctor: the PipeWire server answers" grep -q "✓ pipewire: " "$OUT/doctor.txt"

# A headless display: the daemon needs one, even for a wallpaper stream.
echo "output HEADLESS-1 resolution 1280x720" >"$OUT/sway.conf"
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c "$OUT/sway.conf" >"$OUT/sway.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 50); do ls "$XDG_RUNTIME_DIR"/wayland-? >/dev/null 2>&1 && break; sleep 0.1; done
WAYLAND_DISPLAY=$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-? | head -1)")
export WAYLAND_DISPLAY
"$BIN" daemon --detach --no-instances >"$OUT/daemon.txt" 2>&1
for _ in $(seq 1 50); do "$BIN" status >/dev/null 2>&1 && break; sleep 0.1; done
# Something to draw on: a small wallpaper stream.
"$BIN" wallpaper open wall --size 320x180 --preset bars >"$OUT/open.txt" 2>&1
check "setup: a watched wallpaper stream" watch
sleep 2
"$BIN" status >"$OUT/status-silent.txt" 2>&1
check "status: the PipeWire backend" grep -q "^Audio *pipewire" "$OUT/status-silent.txt"
QUIET=$(levels quiet.txt)
check "silence: low levels (energy $QUIET/10)" test "$QUIET" -le 1

pw-play --target sonolux-test-sink "$OUT/song.wav" >"$OUT/play.txt" 2>&1 &
PLAY=$!
PIDS+=($PLAY)
sleep 2
pw-link -l >"$OUT/links.txt" 2>&1
check "the capture stream is linked to the speaker's monitor" \
    grep -q "sonolux-test-sink:monitor" "$OUT/links.txt"
LOUD=$(levels loud.txt)
check "music: the levels rise (energy $LOUD/10)" test "$LOUD" -ge 3
"$BIN" status >"$OUT/status-playing.txt" 2>&1
check "status: playing" grep -q "^Audio *pipewire.*playing" "$OUT/status-playing.txt"

kill "$PLAY" 2>/dev/null
sleep 2
AFTER=$(levels after.txt)
check "after the music stops: the levels fall (energy $AFTER/10)" test "$AFTER" -le 1

# PipeWire restarts (an update, a crash): capture reconnects by itself.
kill "$WP" "$PW"
sleep 1
start_pipewire 2
linked() { pw-link -l 2>/dev/null | grep -q "sonolux-test-sink:monitor"; }
for _ in $(seq 1 30); do linked && break; sleep 1; done
check "after PipeWire restarts: capture is linked again" linked
for _ in $(seq 1 30); do watch && break; sleep 1; done
pw-play --target sonolux-test-sink "$OUT/song.wav" >"$OUT/play2.txt" 2>&1 &
PIDS+=($!)
sleep 2
AGAIN=$(levels again.txt)
check "after PipeWire restarts: the levels rise again (energy $AGAIN/10)" test "$AGAIN" -ge 3
check "the daemon kept running" "$BIN" status

echo "== PipeWire audio: $PASS passed, $FAIL failed (logs in $OUT)"
[ "$FAIL" -eq 0 ]
