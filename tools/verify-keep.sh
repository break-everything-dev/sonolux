#!/usr/bin/env bash
# Keeping a visualization, with the real binaries on headless sway and a
# 3-second playlist: `sonolux keep` stops the rotation and saves `preset` in
# the config file; switching by hand while kept (next, set) keeps and saves
# the new one; `keep --off` rotates again and removes it; `set --keep`; a
# restarted daemon keeps what the file says, and a reload for another setting
# leaves it alone; `status` marks it; an instance that is not in the file is
# kept without touching the file. Then the control panel: K toggles it, N
# while kept keeps the next one, and the panel saves both in the file.
#
# Usage: tools/verify-keep.sh
# Needs: sway, grim, wtype, python3 (3.11+, for tomllib).
# Build first: cargo build -p sonolux -p sonolux-gui
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
BIN=${SONOLUX:-$TARGET/debug/sonolux}
GUI=${SONOLUX_GUI:-$TARGET/debug/sonolux-gui}
OUT=${OUT:-$(mktemp -d /tmp/sonolux-keep-XXXX)}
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

# field INSTANCE preset|kept|paused: from `sonolux status --json`.
field() {
    "$BIN" status --json 2>/dev/null | python3 -c "
import json, sys
d = json.load(sys.stdin)
i = next((i for i in d['instances'] if i['name'] == sys.argv[1]), None)
print('' if i is None else (i['preset'] if sys.argv[2] == 'preset' else str(i[sys.argv[2]]).lower()))" "$1" "$2"
}
# saved INSTANCE: the instance's `preset` in the config file ("-" if none).
saved() {
    python3 -c "
import sys, tomllib
cfg = tomllib.load(open(sys.argv[1], 'rb'))
i = next((i for i in cfg.get('instance', []) if i.get('name') == sys.argv[2]), {})
print(i.get('preset', '-'))" "$SONOLUX_CONFIG" "$1"
}
# stays INSTANCE SECS: the preset does not change for SECS seconds.
stays() {
    local first now
    first=$(field "$1" preset)
    for _ in $(seq 1 $(( $2 * 2 ))); do
        sleep 0.5
        now=$(field "$1" preset)
        [ "$now" = "$first" ] || { echo "      (changed: $first -> $now)"; return 1; }
    done
}
# changes INSTANCE SECS: the preset changes within SECS seconds.
changes() {
    local first
    first=$(field "$1" preset)
    for _ in $(seq 1 $(( $2 * 2 ))); do
        sleep 0.5
        [ "$(field "$1" preset)" != "$first" ] && return 0
    done
    return 1
}
# soon SECS CMD...: CMD succeeds within SECS seconds.
soon() {
    local secs=$1; shift
    for _ in $(seq 1 $(( secs * 4 ))); do "$@" && return 0; sleep 0.25; done
    return 1
}
is() { [ "$($1 "${@:2:$#-2}")" = "${!#}" ]; } # is FUNC ARGS... EXPECTED
export BIN
export -f field saved # for the checks that run in `bash -c`

export XDG_RUNTIME_DIR="$OUT/run"
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
export SONOLUX_CONFIG="$OUT/config.toml" HOME="$OUT/home" XDG_CONFIG_HOME="$OUT/home/.config" XDG_STATE_HOME="$OUT/home/.local/state"
mkdir -p "$HOME"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK SONOLUX_GPU SONOLUX_SOCKET
cat >"$SONOLUX_CONFIG" <<EOF
# A comment that must survive.
[audio]
backend = "synthetic"
[playlist]
duration_secs = 3
switch_on_beat = false
shuffle = false
[render]
transition_secs = 0
[[instance]]
name = "desktop"
anchor = "bottom"
height = "50%"
EOF
echo "output HEADLESS-1 resolution 1280x720" >"$OUT/sway.conf"
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c "$OUT/sway.conf" >"$OUT/sway.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 50); do ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock >/dev/null 2>&1 && break; sleep 0.1; done
export SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock)
export WAYLAND_DISPLAY=$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-? | head -1)")
echo "== keep: WAYLAND_DISPLAY=$WAYLAND_DISPLAY out=$OUT"

"$BIN" daemon --detach >"$OUT/daemon.txt" 2>&1
soon 10 "$BIN" status >/dev/null 2>&1
sleep 1

# ---------------------------------------------------------- the command line
check "at first: not kept" is field desktop kept false
check "at first: the playlist rotates (3 s)" changes desktop 8

"$BIN" keep >"$OUT/keep.txt" 2>&1
KEPT=$(field desktop preset)
check "keep: says so" grep -q "^desktop: keeping .*($KEPT)" "$OUT/keep.txt"
check "keep: saved in the config file" is saved desktop "$KEPT"
check "keep: the comment survives" grep -q "^# A comment that must survive." "$SONOLUX_CONFIG"
check "keep: no rotation for 8 s" stays desktop 8
"$BIN" status >"$OUT/status.txt" 2>&1
check "status: marked (kept)" grep -q "^desktop .*$KEPT (kept)" "$OUT/status.txt"

"$BIN" next >"$OUT/next.txt" 2>&1
NEXT=$(field desktop preset)
check "next while kept: another one, kept" bash -c "[ '$NEXT' != '$KEPT' ] && grep -q ', kept$' '$OUT/next.txt'"
check "next while kept: saved" is saved desktop "$NEXT"
check "next while kept: no rotation" stays desktop 7
"$BIN" set bars >/dev/null 2>&1
check "set while kept: kept and saved" bash -c "[ \"\$(field desktop preset)\" = bars ] && [ \"\$(saved desktop)\" = bars ]"

"$BIN" keep --off >"$OUT/off.txt" 2>&1
check "keep --off: says so" grep -q "the playlist changes it again" "$OUT/off.txt"
check "keep --off: removed from the config file" is saved desktop -
check "keep --off: not kept" is field desktop kept false
check "keep --off: the playlist rotates again" changes desktop 8

"$BIN" set wave --keep >/dev/null 2>&1
check "set --keep: wave, kept and saved" bash -c \
    "[ \"\$(field desktop preset)\" = wave ] && [ \"\$(field desktop kept)\" = true ] && [ \"\$(saved desktop)\" = wave ]"

# A reload for another setting (as the control panel saves) leaves it alone.
sed -i 's/^height = "50%"/height = "40%"/' "$SONOLUX_CONFIG"
"$BIN" reload >/dev/null 2>&1
sleep 1
check "a reload for another setting: still wave, kept" bash -c \
    "[ \"\$(field desktop preset)\" = wave ] && [ \"\$(field desktop kept)\" = true ]"

# A new daemon reads it from the file.
"$BIN" quit >/dev/null 2>&1
sleep 1
"$BIN" daemon --detach >"$OUT/daemon2.txt" 2>&1
soon 10 "$BIN" status >/dev/null 2>&1
sleep 1
check "a new daemon: wave, kept" bash -c "[ \"\$(field desktop preset)\" = wave ] && [ \"\$(field desktop kept)\" = true ]"
check "a new daemon: no rotation" stays desktop 7

# An instance that is not in the config file: kept, the file untouched.
"$BIN" start extra --mode window >/dev/null 2>&1
soon 10 bash -c "[ -n \"\$(field extra preset)\" ]"
check "an instance not in the file: not kept at first" is field extra kept false
cp "$SONOLUX_CONFIG" "$OUT/before-extra.toml"
"$BIN" keep -i extra >/dev/null 2>&1
check "an instance not in the file: kept" is field extra kept true
check "an instance not in the file: the file is untouched" cmp -s "$SONOLUX_CONFIG" "$OUT/before-extra.toml"
"$BIN" stop extra >/dev/null 2>&1

# ---------------------------------------------------------- the control panel
if [ -x "$GUI" ] && command -v wtype >/dev/null; then
    # wtype's virtual keyboard is new each time: give the panel a moment to
    # get keyboard focus from it before the key.
    press() { wtype -s 1500 "$1"; }
    LIBGL_ALWAYS_SOFTWARE=1 "$GUI" >"$OUT/gui.log" 2>&1 &
    PIDS+=($!)
    sleep 8
    press k
    check "panel, K: not kept" soon 8 is field desktop kept false
    check "panel, K: removed from the file" soon 8 is saved desktop -
    press k
    check "panel, K again: kept" soon 8 is field desktop kept true
    check "panel, K again: saved" soon 8 is saved desktop "$(field desktop preset)"
    sleep 1
    grim "$OUT/panel-kept.png"
    BEFORE=$(field desktop preset)
    press n
    check "panel, N while kept: another one" soon 8 bash -c "[ \"\$(field desktop preset)\" != '$BEFORE' ]"
    check "panel, N while kept: saved by the panel" soon 8 is saved desktop "$(field desktop preset)"
    check "panel, N while kept: still kept" is field desktop kept true
    press p
    check "panel, P: paused" soon 8 is field desktop paused true
    press " "
    check "panel, Space: resumed" soon 8 is field desktop paused false
    check "panel: the comment survives" grep -q "^# A comment that must survive." "$SONOLUX_CONFIG"
else
    echo "SKIP  the control panel (needs $GUI and wtype)"
fi

echo "== keep: $PASS passed, $FAIL failed (logs in $OUT)"
[ "$FAIL" -eq 0 ]
