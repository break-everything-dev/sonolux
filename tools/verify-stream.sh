#!/usr/bin/env bash
# Verify stream instances (`sonolux wallpaper open`) with the real sonolux
# binary, a private PipeWire with WirePlumber, and headless sway:
# `open` starts the daemon without the config's visualizers and answers
# with a node and serial; a consumer gets RGBA frames at the frame rate by
# node and by serial; a picture shows under the visuals; a new size keeps
# the stream (renegotiated); a consumer that cannot take its formats does
# not break it; a stream PipeWire removes comes back; nothing is rendered
# while nobody watches or while paused; streams stop when their owner ends,
# when `open` is not repeated in time, and on `close`, without disturbing a
# window; a bad request starts nothing; streams from the config file start
# with the daemon and come back after PipeWire restarts; `wallpaper
# install` writes the Plasma package. Buffers are one memfd each with the
# frame at offset 0, which is how KPipeWire 6 reads them. With
# qmlscene and KDE's Qt 5 PipeWire module, the wallpaper's own QML (with
# stand-ins for Plasma) shows the stream through KPipeWire.
#
# Usage: tools/verify-stream.sh
# Needs: pipewire, wireplumber, dbus-daemon, sway, python3 + PIL; for the
# KPipeWire part: qmlscene, qml-module-org-kde-pipewire, Xvfb, ImageMagick.
# Build first: cargo build -p sonolux --example pw_video_dump (and the binary)
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
BIN=${SONOLUX:-$TARGET/debug/sonolux}
DUMP=$TARGET/debug/examples/pw_video_dump
OUT=${OUT:-$(mktemp -d /tmp/sonolux-stream-XXXX)}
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
json() { python3 -c "import json,sys; print(json.load(sys.stdin).get('$1'))"; }
# frames TARGET SECS NAME: watch a stream; leaves $OUT/NAME.png and .txt.
frames() { timeout 30 "$DUMP" "$1" "$2" "$OUT/$3.png" ${4:-} >"$OUT/$3.txt" 2>"$OUT/$3.err"; } # target secs name [nv12]
count() { sed -n 's/^FRAMES \([0-9]*\).*/\1/p' "$OUT/$1.txt"; }
fps() { sed -n 's/^FRAMES [0-9]* FPS \([0-9.]*\)/\1/p' "$OUT/$1.txt"; }
# colours NAME X,Y=RRGGBB ...
colours() {
    local name=$1; shift
    python3 - "$OUT/$name.png" "$@" <<'EOF'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert('RGB')
bad = []
for spec in sys.argv[2:]:
    xy, hexc = spec.split('=')
    x, y = map(int, xy.split(','))
    want = tuple(int(hexc[i:i + 2], 16) for i in (0, 2, 4))
    got = im.getpixel((x, y))
    if max(abs(a - b) for a, b in zip(got, want)) > 28:
        bad.append(f"({x},{y}) is {'%02x%02x%02x' % got}, expected {hexc}")
print("      " + ("; ".join(bad) if bad else "colours as expected"))
sys.exit(1 if bad else 0)
EOF
}
cpu_ticks() { awk '{print $14 + $15}' "/proc/$1/stat"; }

python3 - "$OUT" <<'EOF'
import sys
from PIL import Image, ImageDraw
im = Image.new("RGB", (400, 400), (30, 90, 200))
d = ImageDraw.Draw(im)
d.rectangle([0, 0, 199, 199], fill=(220, 40, 40))
d.rectangle([200, 200, 399, 399], fill=(40, 200, 60))
im.save(f"{sys.argv[1]}/quad.png")
EOF

export XDG_RUNTIME_DIR="$OUT/run"
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
export SONOLUX_CONFIG="$OUT/config.toml"
export HOME="$OUT/home" XDG_DATA_HOME="$OUT/home/.local/share" XDG_CACHE_HOME="$OUT/home/.cache" XDG_STATE_HOME="$OUT/home/.local/state"
mkdir -p "$HOME"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK SONOLUX_GPU SONOLUX_SOCKET
# A configured desktop visualizer, which `open` must not start.
cat >"$SONOLUX_CONFIG" <<EOF
[audio]
backend = "synthetic"
[[instance]]
name = "desktop"
EOF
dbus-daemon --session --address="unix:path=$XDG_RUNTIME_DIR/bus" --nofork --nopidfile >/dev/null 2>&1 &
PIDS+=($!)
export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
sleep 0.3
pipewire >"$OUT/pipewire.log" 2>&1 &
PW=$!
PIDS+=($PW)
sleep 0.5
# WirePlumber links consumers to the stream; its Bluetooth part needs logind.
cp -r /usr/share/wireplumber "$OUT/wireplumber"
rm -f "$OUT/wireplumber/bluetooth.lua.d/90-enable-all.lua"
WIREPLUMBER_CONFIG_DIR="$OUT/wireplumber" wireplumber >"$OUT/wireplumber.log" 2>&1 &
WP=$!
PIDS+=($WP)
cat >"$OUT/sway.conf" <<EOF
output HEADLESS-1 resolution 1280x720 position 0,0 bg #204060 solid_color
EOF
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c "$OUT/sway.conf" >"$OUT/sway.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 50); do ls "$XDG_RUNTIME_DIR"/wayland-? >/dev/null 2>&1 && break; sleep 0.1; done
export WAYLAND_DISPLAY=$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-? | head -1)")
sleep 1
echo "== streams: WAYLAND_DISPLAY=$WAYLAND_DISPLAY out=$OUT"

# A light visualization: on a CPU renderer the frame rate depends on it.
"$BIN" --json wallpaper open wall --size 640x360 --preset bars >"$OUT/open.json" 2>"$OUT/open.err"
check "open: starts the daemon and answers" test -s "$OUT/open.json"
NODE=$(json node <"$OUT/open.json")
SERIAL=$(json serial <"$OUT/open.json")
check "open: a node and a serial" test "$NODE" != None -a "$SERIAL" != None
DAEMON=$(pgrep -f "sonolux daemon" | head -1)
PIDS+=($DAEMON)
check "the daemon started without the config's visualizers" bash -c "! '$BIN' status | grep -q '^desktop'"
"$BIN" status >"$OUT/status.txt"
check "status: mode stream, its node" grep -q "^wall .*stream .*pipewire node $NODE" "$OUT/status.txt"

frames "$NODE" 3 by-node
check "watched by node: RGBA 640x360" grep -q "FORMAT VideoFormat::RGBA 640x360" "$OUT/by-node.txt"
F=$(fps by-node)
echo "      ($(count by-node) frames, $F fps)"
check "watched by node: about 30 frames a second" python3 -c "import sys; sys.exit(0 if 20 <= float('${F:-0}') <= 33 else 1)"
frames "serial:$SERIAL" 2 by-serial
check "watched by serial (as newer KPipeWire connects)" test "$(count by-serial)" -gt 20
# KPipeWire 6 maps a shared-memory buffer's file from offset 0 and ignores
# where the frame is in it: each buffer must be its own memfd with the frame
# at the start, or Plasma shows it shifted sideways. pw_video_dump asks for
# buffers as KPipeWire does and also reads them its way.
buffers_ok() { # name
    [ "$(grep -c '^BUFFER' "$OUT/$1.txt")" = 1 ] && grep -q '^BUFFER DataType::MemFd mapoffset 0$' "$OUT/$1.txt" &&
        grep -qE '^KPIPEWIRE-VIEW same [1-9][0-9]* differs 0$' "$OUT/$1.txt"
}
check "buffers: one memfd each, frame at offset 0 (as KPipeWire 6 reads it)" buffers_ok by-node

"$BIN" --json wallpaper open wall --size 800x450 --background "$OUT/quad.png" --fit contain >"$OUT/open2.json"
SERIAL2=$(json serial <"$OUT/open2.json")
check "a new size: the same stream (same serial)" test "$SERIAL2" = "$SERIAL"
frames "serial:$SERIAL2" 2 picture
check "a new size: renegotiated to 800x450" grep -q "800x450" "$OUT/picture.txt"
check "a new size: new buffers, still one memfd each at offset 0" buffers_ok picture
# Contain: 450x450 in the middle (x 175..625), black bars at the sides.
check "a picture under the visuals (contain)" colours picture 50,225=000000 750,225=000000 200,20=dc2828 600,430=28c83c
see_through() {
    python3 - "$BIN" <<'EOF'
import json, subprocess, sys
st = json.loads(subprocess.check_output([sys.argv[1], "status", "--json"]))
shown = next(i for i in st["instances"] if i["name"] == "wall")["preset"]
presets = json.loads(subprocess.check_output([sys.argv[1], "--json", "list", "presets"]))
print(f"      ({shown})")
sys.exit(0 if next(p for p in presets if p["id"] == shown)["transparent"] else 1)
EOF
}
check "a picture: the visualization is a see-through one" see_through

preset_of() { "$BIN" status --json | python3 -c "import json,sys; print(next(i['preset'] for i in json.load(sys.stdin)['instances'] if i['name'] == 'wall'))"; }
"$BIN" next -i wall >/dev/null
P_NEXT=$(preset_of)
"$BIN" palette ocean -i wall >/dev/null
"$BIN" --json wallpaper open wall --size 800x450 --background "$OUT/quad.png" --fit contain >"$OUT/open3.json"
check "the same open again (keep-alive): changes nothing" test "$(json serial <"$OUT/open3.json")" = "$SERIAL2"
check "the same open again: a preset chosen meanwhile stays" test "$(preset_of)" = "$P_NEXT"
check "the same open again: a palette chosen meanwhile stays" bash -c "'$BIN' status | grep -q '^wall .* ocean '"

sleep 2
T1=$(cpu_ticks "$DAEMON"); sleep 5; T2=$(cpu_ticks "$DAEMON")
echo "      ($((T2 - T1)) CPU ticks in 5 s)"
check "nobody watching: (almost) no work" test $((T2 - T1)) -lt 50
"$BIN" pause >/dev/null
frames "serial:$SERIAL2" 3 paused
echo "      ($(count paused) frames while paused)"
check "paused: no new frames" test "$(count paused)" -le 2
"$BIN" resume >/dev/null

# A consumer that only takes NV12 (PipeWire may convert, or the link
# fails): the stream stays.
frames "serial:$SERIAL2" 3 nv12 nv12
echo "      ($(count nv12) frames for the NV12-only consumer)"
check "a consumer that cannot take its formats: the stream stays" test "$(json serial < <("$BIN" --json wallpaper open wall --size 800x450 --background "$OUT/quad.png" --fit contain))" = "$SERIAL2"
frames "serial:$SERIAL2" 2 after-nv12
check "a consumer that cannot take its formats: others still watch" test "$(count after-nv12)" -gt 10

# PipeWire removes a stream: it comes back, as a new one.
"$BIN" --json wallpaper open killme --size 320x180 --preset bars >"$OUT/killme.json"
pw-cli destroy "$(json node <"$OUT/killme.json")" >/dev/null 2>&1
sleep 4
"$BIN" --json wallpaper open killme --size 320x180 --preset bars >"$OUT/killme2.json"
check "a stream PipeWire removed comes back (a new serial)" bash -c "[ \"\$(python3 -c \"import json; print(json.load(open('$OUT/killme2.json')).get('serial'))\")\" != \"\$(python3 -c \"import json; print(json.load(open('$OUT/killme.json')).get('serial'))\")\" ]"
frames "serial:$(json serial <"$OUT/killme2.json")" 2 killme
check "a stream PipeWire removed comes back: watched" test "$(count killme)" -gt 10
"$BIN" wallpaper close killme >/dev/null

"$BIN" --json wallpaper open badpal --size 320x180 --palette no-such-palette >"$OUT/badpal.json" 2>&1
CODE=$?
check "a bad request: refused (exit $CODE)" test "$CODE" != 0
check "a bad request: starts nothing" bash -c "! '$BIN' status | grep -q '^badpal'"

# A window, whose drawing must not suffer from streams coming and going.
"$BIN" start mini --mode window --preset bars >/dev/null 2>&1
win_fps() { "$BIN" status --json | python3 -c "import json,sys; print(round(next((i['fps'] for i in json.load(sys.stdin)['instances'] if i['name'] == 'mini'), 0)))"; }

sleep 300 &
SLEEPER=$!
PIDS+=($SLEEPER)
"$BIN" wallpaper open owned --size 320x180 --owner "$SLEEPER" >/dev/null
"$BIN" wallpaper open expiring --size 320x180 --expire 10 >/dev/null
"$BIN" wallpaper open closing --size 320x180 >/dev/null
"$BIN" wallpaper close closing >/dev/null
check "close: stops it" bash -c "! '$BIN' status | grep -q '^closing'"
kill "$SLEEPER"
sleep 20
"$BIN" status >"$OUT/status2.txt"
check "its owner ended: stopped (after 15 s)" bash -c "! grep -q '^owned' '$OUT/status2.txt'"
check "not opened again in time: stopped" bash -c "! grep -q '^expiring' '$OUT/status2.txt'"
check "the others go on" grep -q "^wall " "$OUT/status2.txt"
sleep 2
W=$(win_fps)
echo "      (the window draws at $W fps)"
check "a window keeps drawing while streams stop" test "${W:-0}" -gt 3
"$BIN" stop mini >/dev/null
check "close: refuses a visualizer that is not a stream" bash -c "! '$BIN' wallpaper close wall-not-there 2>/dev/null"

"$BIN" wallpaper install >"$OUT/install.txt"
PKG="$XDG_DATA_HOME/plasma/wallpapers/io.github.break_everything_dev.sonolux"
check "install: the Plasma package" test -f "$PKG/metadata.json" -a -f "$PKG/contents/ui/main.qml" -a -f "$PKG/contents/ui/config.qml"
check "install: the wallpaper runs this sonolux" grep -q "\"$(readlink -f "$BIN")\"" "$PKG/contents/ui/main.qml"
check "install: no placeholder left" bash -c "! grep -rq '@SONOLUX_BIN@' '$PKG'"
"$BIN" wallpaper uninstall >/dev/null
check "uninstall: removed" test ! -e "$PKG"

# The wallpaper's own QML, with KPipeWire (Qt 5 here; stand-ins for Plasma).
QML5=/usr/lib/x86_64-linux-gnu/qt5/qml/org/kde/pipewire
if command -v qmlscene >/dev/null && [ -d "$QML5" ] && command -v Xvfb >/dev/null && command -v import >/dev/null; then
    H="$OUT/plasma"
    mkdir -p "$H/stubs/org/kde/plasma/plasmoid" "$H/stubs/org/kde/plasma/plasma5support" "$H/ui"
    printf 'module org.kde.plasma.plasmoid\nWallpaperItem 1.0 WallpaperItem.qml\n' >"$H/stubs/org/kde/plasma/plasmoid/qmldir"
    cat >"$H/stubs/org/kde/plasma/plasmoid/WallpaperItem.qml" <<EOF
import QtQuick 2.15
Item {
    property var configuration: ({ Visualization: "", Palette: "preset", Image: "file://$OUT/quad.png",
                                   Fit: "contain", Halo: 0, Scale: 0.5 })
}
EOF
    printf 'module org.kde.plasma.plasma5support\nDataSource 1.0 DataSource.qml\n' >"$H/stubs/org/kde/plasma/plasma5support/qmldir"
    # Runs nothing: logs the command, and answers `open` with reply.json.
    cat >"$H/stubs/org/kde/plasma/plasma5support/DataSource.qml" <<EOF
import QtQuick 2.15
Item {
    id: ds
    property string engine
    property var connectedSources: []
    property string last
    signal newData(string sourceName, var data)
    function connectSource(s) { console.log("CMD " + s); last = s; if (s.indexOf(" 'open' ") >= 0) answer.start() }
    function disconnectSource(s) {}
    Timer {
        id: answer
        interval: 200
        onTriggered: {
            var x = new XMLHttpRequest()
            x.open("GET", "file://$H/reply.json", false)
            x.send()
            ds.newData(ds.last, { "stdout": x.responseText, "stderr": "", "exit code": x.responseText ? 0 : 1 })
        }
    }
}
EOF
    for f in main.qml Stream.qml; do
        sed -e 's/^import QtQuick$/import QtQuick 2.15/' -e 's/^import QtQuick.Window$/import QtQuick.Window 2.15/' \
            -e 's/^import org.kde.plasma.plasmoid$/import org.kde.plasma.plasmoid 1.0/' \
            -e 's/^import org.kde.plasma.plasma5support as P5Support$/import org.kde.plasma.plasma5support 1.0 as P5Support/' \
            -e 's/^import org.kde.pipewire as PipeWire$/import org.kde.pipewire 0.1 as PipeWire/' \
            -e "s|@SONOLUX_BIN@|$BIN|g" "$ROOT/data/plasma/wallpaper/contents/ui/$f" >"$H/ui/$f"
    done
    cat >"$H/harness.qml" <<'EOF'
import QtQuick 2.15
import QtQuick.Window 2.15
Window {
    width: 1280; height: 720; visible: true; color: "grey"
    Loader { anchors.fill: parent; source: "ui/main.qml" }
    Timer { interval: 7000; running: true; onTriggered: Qt.quit() }
}
EOF
    Xvfb :93 -screen 0 1280x720x24 >"$OUT/xvfb.log" 2>&1 &
    XV=$!
    PIDS+=($XV)
    sleep 1
    : >"$H/reply.json"
    DISPLAY=:93 QML2_IMPORT_PATH="$H/stubs" QML_XHR_ALLOW_FILE_READ=1 timeout 10 qmlscene "$H/harness.qml" >"$H/ask.log" 2>&1
    CMD=$(grep -m1 "CMD .*'open'" "$H/ask.log" | sed -e 's/^qml: CMD //' -e 's/ # [0-9]*$//')
    echo "      wallpaper runs: ${CMD#*/sonolux\' }"
    check "plasma: the wallpaper's command works (sh -c, as Plasma runs it)" bash -c "sh -c \"\$1\" >'$H/reply.json'" _ "$CMD"
    check "plasma: half the screen at Scale 0.5, the picture, contain" bash -c "echo \"\$1\" | grep -q \"'--size' '640x360'.*'--background' '$OUT/quad.png' '--fit' 'contain'\"" _ "$CMD"
    DISPLAY=:93 QML2_IMPORT_PATH="$H/stubs" QML_XHR_ALLOW_FILE_READ=1 timeout 12 qmlscene "$H/harness.qml" >"$H/show.log" 2>&1 &
    Q=$!
    sleep 5
    DISPLAY=:93 import -window root "$OUT/kpipewire.png"
    wait "$Q"
    # The 640x360 frame shown at 1280x720: contain puts the picture at x 280..1000.
    # (Top corners: visualizations rarely draw there.)
    # Letterbox samples near the top: the bars can reach mid-height.
    check "plasma: KPipeWire shows the stream (picture and bars)" colours kpipewire 100,15=000000 1180,15=000000 300,20=dc2828 980,20=1e5ac8
    check "plasma: the wallpaper closes its stream when it goes" grep -q "CMD .*'close' 'wallpaper-" "$H/show.log"
    kill "$XV" 2>/dev/null
else
    echo "SKIP  plasma: needs qmlscene, KDE's Qt 5 PipeWire QML module, Xvfb and ImageMagick"
fi

check "the daemon kept running" kill -0 "$DAEMON"

# Streams from the config file start with the daemon, and come back after
# PipeWire restarts, with no request to wake the daemon up.
"$BIN" quit >/dev/null
sleep 1
cat >>"$SONOLUX_CONFIG" <<EOF
[[instance]]
name = "cfgstream"
mode = "stream"
width = 320
height = 180
EOF
"$BIN" daemon >"$OUT/daemon2.log" 2>&1 &
DAEMON2=$!
PIDS+=($DAEMON2)
nodes() { pw-cli ls Node 2>/dev/null | grep -c "sonolux.cfgstream"; }
sleep 4
check "a stream in the config file: up at start" test "$(nodes)" -ge 1
kill "$WP" "$PW"
sleep 1
pipewire >"$OUT/pipewire2.log" 2>&1 &
PIDS+=($!)
sleep 0.5
WIREPLUMBER_CONFIG_DIR="$OUT/wireplumber" wireplumber >"$OUT/wireplumber2.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 30); do [ "$(nodes)" -ge 1 ] && break; sleep 1; done
check "after PipeWire restarts: the stream comes back by itself" test "$(nodes)" -ge 1
check "the daemon kept running" kill -0 "$DAEMON2"
echo "== streams: $PASS passed, $FAIL failed (logs in $OUT)"
[ "$FAIL" = 0 ]
