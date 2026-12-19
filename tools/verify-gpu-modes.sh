#!/usr/bin/env bash
# Verify render.gpu and the GPU fall-back on headless sway (Wayland) and Xvfb
# (X11), with the real sonolux binary:
#
#   * render.gpu = "software" keeps the visualizer on Mesa's CPU renderer
#     (and its environment says so);
#   * changing the setting while it runs restarts it in place (same pid,
#     same visualizations), in both directions, with the OpenGL environment
#     of the new mode; the control socket answers throughout, and
#     `sonolux events` follows the restart;
#   * a GPU that cannot draw makes it fall back to software rendering, and
#     it returns to the GPU once the GPU works again;
#   * a GPU reset restarts it on a clean driver; three in ten minutes send
#     it to software rendering (or, on the CPU already, end `run` with 7);
#   * a window that cannot draw does not linger as a dead instance;
#   * no probe processes are left behind;
#   * a broken GPU driver (with Mesa's CPU renderer intact) still shows the
#     visualizer; with no working OpenGL at all, `sonolux run` fails with
#     exit status 7 instead of pretending to play;
#   * `sonolux render`, `probe-graphics` and `doctor` follow the setting.
#
# The GPU is simulated with SONOLUX_DEBUG_GPU (see crates/sonolux/src/graphics.rs):
# this machine's Mesa renderer stands in for a GPU that a test can break.
# /proc/PID/environ shows a process's environment as it was started, so the
# OpenGL variables are checked after in-place restarts (a fresh process sets
# them itself, which /proc does not show).
#
# Usage: tools/verify-gpu-modes.sh
# Needs: sway, Xvfb, python3. Build first: cargo build -p sonolux
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN=${SONOLUX:-${CARGO_TARGET_DIR:-$ROOT/target}/debug/sonolux}
OUT=${OUT:-$(mktemp -d /tmp/sonolux-gpu-XXXX)}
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

# status FIELD: one value from `sonolux status --json` ("-" if unavailable).
status() {
    "$BIN" status --json 2>/dev/null | python3 -c "
import json, sys
try:
    st = json.load(sys.stdin)
except Exception:
    print('-'); sys.exit()
g = st.get('graphics') or {}
i = (st.get('instances') or [{}])[0]
v = {'pid': st.get('pid'), 'uptime': st.get('uptime_secs'), 'requested': g.get('requested'),
     'active': g.get('active'), 'software': g.get('software'), 'renderer': g.get('renderer'),
     'problem': g.get('problem'), 'preset': i.get('preset'), 'instance_problem': i.get('problem'),
     'outputs': ','.join(i.get('outputs') or [])}['$1']
print('-' if v is None else str(v).lower() if isinstance(v, bool) else v)"
}
# until SECONDS FIELD VALUE: wait until the field has the value.
until_is() {
    local i
    for i in $(seq 1 $(( $1 * 5 ))); do [ "$(status "$2")" = "$3" ] && return 0; sleep 0.2; done
    echo "      ($2 is $(status "$2"), wanted $3)"
    return 1
}
# shown SECONDS: wait until the first instance is on some output.
shown() {
    local i o
    for i in $(seq 1 $(( $1 * 5 ))); do o=$(status outputs); [ -n "$o" ] && [ "$o" != - ] && return 0; sleep 0.2; done
    echo "      (not on any output)"
    return 1
}
# pings: the control socket answers 40 times in a row (about 3 seconds).
pings() {
    local i
    for i in $(seq 1 40); do "$BIN" ping >/dev/null 2>&1 || { echo "      (ping $i failed)"; return 1; }; sleep 0.05; done
}
has_env() { tr '\0' '\n' <"/proc/$1/environ" | grep -qx "$2"; }
lacks_env() { ! tr '\0' '\n' <"/proc/$1/environ" | grep -q "^$2="; }
log_has() { local i; for i in $(seq 1 $(( $3 * 5 ))); do grep -q "$2" "$1" && return 0; sleep 0.2; done; return 1; }
set_gpu() { sed -i "s/^gpu = .*/gpu = \"$1\"/" "$SONOLUX_CONFIG"; "$BIN" reload >/dev/null; }

export XDG_RUNTIME_DIR="$OUT/run"
# The usage history stays in the sandbox, not in your own.
export XDG_STATE_HOME="$OUT/state"
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
export SONOLUX_CONFIG="$OUT/config.toml"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK SONOLUX_GPU SONOLUX_DEBUG_GPU
cat >"$SONOLUX_CONFIG" <<EOF
[render]
gpu = "software"
[audio]
backend = "synthetic"
[playlist]
duration_secs = 0
EOF
echo "output HEADLESS-1 resolution 1280x720 bg #204060 solid_color" >"$OUT/sway.conf"
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c "$OUT/sway.conf" >"$OUT/sway.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 50); do ls "$XDG_RUNTIME_DIR"/wayland-? >/dev/null 2>&1 && break; sleep 0.1; done
export WAYLAND_DISPLAY=$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-? | head -1)")
echo "== GPU modes on sway: WAYLAND_DISPLAY=$WAYLAND_DISPLAY out=$OUT"

# --- 1. render.gpu = "software" --------------------------------------------
"$BIN" daemon >"$OUT/daemon1.log" 2>&1 &
PIDS+=($!)
DAEMON=$!
check "software: draws on the CPU as asked" until_is 10 active software
check "software: status names the CPU renderer" until_is 5 software true
case "$(status renderer)" in *llvmpipe* | *softpipe*) ok "software: renderer is $(status renderer)" ;; *) ko "software: renderer is $(status renderer)" ;; esac
"$BIN" set wave >/dev/null
PRESET=$(status preset)

# --- 2. switching while running -------------------------------------------
"$BIN" events >"$OUT/events.log" 2>&1 &
EVENTS=$!
PIDS+=($EVENTS)
sleep 0.5
set_gpu auto
check "socket: answers all through the restart" pings
check "auto: the setting applies without a manual restart" until_is 10 active auto
check "auto: same process (restarted in place)" test "$(status pid)" = "$DAEMON"
check "auto: same visualization after the restart" test "$(status preset)" = "$PRESET"
check "auto: the software environment is gone" lacks_env "$DAEMON" LIBGL_ALWAYS_SOFTWARE
check "auto: status says auto was asked for" test "$(status requested)" = auto
"$BIN" next >/dev/null
check "events: the subscriber followed the restart" kill -0 "$EVENTS"
check "events: and hears the new process" grep -q "preset" "$OUT/events.log"
kill "$EVENTS" 2>/dev/null
set_gpu software
check "software again: switched back in place" until_is 10 active software
check "software again: same process" test "$(status pid)" = "$DAEMON"
check "software again: Mesa told to render on the CPU" has_env "$DAEMON" LIBGL_ALWAYS_SOFTWARE=1
check "software again: glvnd limited to Mesa's GLX" has_env "$DAEMON" __GLX_VENDOR_LIBRARY_NAME=mesa
check "software again: and to Mesa's EGL" has_env "$DAEMON" "__EGL_VENDOR_LIBRARY_FILENAMES=$(ls /usr/share/glvnd/egl_vendor.d/*mesa*.json /etc/glvnd/egl_vendor.d/*mesa*.json 2>/dev/null | head -1)"
# Changing it back before the restart has finished must not get stuck on the CPU.
sed -i 's/^gpu = .*/gpu = "auto"/' "$SONOLUX_CONFIG"
"$BIN" reload >/dev/null
sed -i 's/^gpu = .*/gpu = "software"/' "$SONOLUX_CONFIG"
"$BIN" reload >/dev/null
sed -i 's/^gpu = .*/gpu = "auto"/' "$SONOLUX_CONFIG"
"$BIN" reload >/dev/null
check "quick changes: ends where the setting ends (auto)" until_is 15 active auto
set_gpu software
check "quick changes: and back to software" until_is 15 active software
"$BIN" quit >/dev/null
wait "$DAEMON" 2>/dev/null

# --- 3. a GPU that fails, and comes back -----------------------------------
sed -i 's/^gpu = .*/gpu = "auto"/' "$SONOLUX_CONFIG"
export SONOLUX_DEBUG_GPU="$OUT/gpu"
mkdir -p "$SONOLUX_DEBUG_GPU"
touch "$SONOLUX_DEBUG_GPU/fail"
"$BIN" daemon >"$OUT/daemon2.log" 2>&1 &
PIDS+=($!)
DAEMON=$!
check "fall-back: a broken GPU sends it to software rendering" until_is 10 active software
check "fall-back: still the same process" test "$(status pid)" = "$DAEMON"
check "fall-back: it still shows something" shown 5
case "$(status problem)" in *"simulated GPU failure"*"until it works again"*) ok "fall-back: status explains why" ;; *) ko "fall-back: problem is '$(status problem)'" ;; esac
check "fall-back: the setting itself is unchanged" test "$(status requested)" = auto
"$BIN" set wave >/dev/null
rm "$SONOLUX_DEBUG_GPU/fail"
check "recovery: back on the GPU once it works" until_is 20 active auto
check "recovery: nothing left to report" until_is 5 problem -
check "recovery: same process" test "$(status pid)" = "$DAEMON"
check "recovery: same visualization" test "$(status preset)" = wave
# A window that cannot draw while the GPU otherwise works: it goes away
# instead of lingering as a dead "no output" instance.
touch "$SONOLUX_DEBUG_GPU/fail"
"$BIN" fullscreen >/dev/null 2>&1
sleep 2
check "failed window: not left behind" sh -c "! '$BIN' list instances 2>/dev/null | grep -q fullscreen"
check "failed window: the rest keeps drawing on the GPU" test "$(status active)" = auto
rm "$SONOLUX_DEBUG_GPU/fail"

# --- 4. GPU resets ------------------------------------------------------------
touch "$SONOLUX_DEBUG_GPU/reset"
check "reset: restarts on a clean driver" log_has "$OUT/daemon2.log" "simulated GPU reset.*restarting to recover" 10
check "reset: back on the GPU" until_is 10 active auto
check "reset: same process" test "$(status pid)" = "$DAEMON"
touch "$SONOLUX_DEBUG_GPU/reset"
sleep 3
touch "$SONOLUX_DEBUG_GPU/reset"
check "resets: the third in ten minutes means software rendering" \
    log_has "$OUT/daemon2.log" "the GPU keeps failing; switching to software rendering" 10
check "resets: and back once the GPU checks out" log_has "$OUT/daemon2.log" "the GPU works again" 20
check "resets: the daemon survived all of it" kill -0 "$DAEMON"
check "probes: no zombie processes left" test "$(ps --ppid "$DAEMON" -o stat= | grep -c Z)" = 0
"$BIN" quit >/dev/null
wait "$DAEMON" 2>/dev/null
# On the CPU by choice, three resets: `run` gives up with status 7.
"$BIN" --gpu software run --mode window --audio-backend synthetic >"$OUT/sw-resets.log" 2>&1 &
RUN=$!
until_is 10 active software >/dev/null
for n in 1 2 3; do
    touch "$SONOLUX_DEBUG_GPU/reset"
    for _ in $(seq 1 50); do [ -e "$SONOLUX_DEBUG_GPU/reset" ] || break; sleep 0.2; done
    sleep 2
done
for _ in $(seq 1 50); do kill -0 "$RUN" 2>/dev/null || break; sleep 0.2; done
wait "$RUN"
check "software resets: run ends with status 7" test $? = 7
unset SONOLUX_DEBUG_GPU

# --- 5. broken GPU driver; no OpenGL at all ---------------------------------
# A GPU driver that cannot load (Mesa's CPU renderer still there): before,
# `sonolux run` said nothing useful and showed nothing.
env LIBGL_DRIVERS_PATH=/nonexistent MESA_LOADER_DRIVER_OVERRIDE=doesnotexist GALLIUM_DRIVER=doesnotexist \
    "$BIN" run --mode window --audio-backend synthetic >"$OUT/broken-driver.log" 2>&1 &
RUN=$!
PIDS+=($RUN)
check "broken driver: falls back and shows the visualizer" until_is 15 active software
check "broken driver: on screen" shown 5
check "broken driver: it says why" grep -q "the GPU cannot draw.*switching to software rendering" "$OUT/broken-driver.log"
"$BIN" quit >/dev/null
wait "$RUN"
check "broken driver: quits normally" test $? = 0
# No OpenGL implementation at all (libglvnd finds no EGL vendor).
mkdir -p "$OUT/no-vendors"
timeout 60 env __EGL_VENDOR_LIBRARY_DIRS="$OUT/no-vendors" \
    "$BIN" run --mode window --audio-backend synthetic >"$OUT/no-gl.log" 2>&1
CODE=$?
check "no OpenGL: run fails with exit status 7 (was 0)" test "$CODE" = 7
check "no OpenGL: it tried software rendering first" grep -q "switching to software rendering" "$OUT/no-gl.log"
check "no OpenGL: and says what is wrong" grep -q "cannot draw\|cannot show the visualizer" "$OUT/no-gl.log"

# --- 6. render, probe, doctor ---------------------------------------------------
"$BIN" --gpu software render --preset bars --out "$OUT/sw.png" >/dev/null 2>"$OUT/render-sw.log"
check "render: --gpu software renders" test -s "$OUT/sw.png"
mkdir -p "$OUT/gpu2" && touch "$OUT/gpu2/fail"
SONOLUX_DEBUG_GPU="$OUT/gpu2" "$BIN" render --preset bars --out "$OUT/fallback.png" >/dev/null 2>"$OUT/render-fb.log"
check "render: falls back to the CPU when the GPU fails" test -s "$OUT/fallback.png"
check "render: and says so" grep -q "rendering on the CPU instead" "$OUT/render-fb.log"
"$BIN" probe-graphics >"$OUT/probe.json" 2>/dev/null
check "probe-graphics: reports the renderer" grep -q '"renderer"' "$OUT/probe.json"
"$BIN" doctor >"$OUT/doctor.txt" 2>&1
check "doctor: shows the mode" grep -q "render.gpu = auto" "$OUT/doctor.txt"
check "doctor: checks the software fall-back" grep -q "software rendering available" "$OUT/doctor.txt"

# --- 7. X11 (GLX/EGL through Xvfb) ----------------------------------------------
Xvfb :87 -screen 0 1024x768x24 >"$OUT/xvfb.log" 2>&1 &
PIDS+=($!)
sleep 1
(
    unset WAYLAND_DISPLAY
    export DISPLAY=:87
    "$BIN" --gpu software run --mode window --audio-backend synthetic >"$OUT/x11.log" 2>&1 &
    RUN=$!
    ok_x11=1
    until_is 10 active software || ok_x11=0
    until_is 5 software true || ok_x11=0
    shown 5 || ok_x11=0
    "$BIN" quit >/dev/null 2>&1
    wait "$RUN" 2>/dev/null
    [ "$ok_x11" = 1 ]
) && ok "x11: software mode on Xvfb" || ko "x11: software mode on Xvfb"

echo "== $PASS passed, $FAIL failed (logs in $OUT)"
[ "$FAIL" = 0 ]
