#!/usr/bin/env bash
# Verify background pictures with the real sonolux binary on headless sway:
# `sonolux background IMAGE` shows the picture under the visuals at once and
# saves it for a configured instance; the fits place it as documented; it
# follows opacity, shows while paused, follows an edited file, accepts
# WebP and JPEG XL, and `wallpaper` finds the Plasma wallpaper; bad files are
# refused by the command and reported by `status` when they come from the
# config file; `none` removes it.
#
# Usage: tools/verify-background.sh
# Needs: sway, grim, python3 + PIL. Build first: cargo build -p sonolux
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
BIN=${SONOLUX:-$TARGET/debug/sonolux}
OUT=${OUT:-$(mktemp -d /tmp/sonolux-background-XXXX)}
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
field() { # field KEY [INSTANCE]: from `sonolux status --json`
    "$BIN" status --json 2>/dev/null | python3 -c "
import json, sys
st = json.load(sys.stdin)
i = next((i for i in st['instances'] if i['name'] == '${2:-desktop}'), {})
bg = i.get('background') or [None, None]
print({'image': bg[0], 'fit': bg[1], 'error': i.get('background_error'), 'preset': i.get('preset')}['$1'])" 2>/dev/null || echo -
}
until_field() { local i; for i in $(seq 1 50); do [ "$(field "$1" "${3:-desktop}")" = "$2" ] && return 0; sleep 0.2; done; return 1; }
# looks NAME X,Y=RRGGBB ...: a fresh screenshot has (within 24) these colours there.
looks() {
    local name=$1; shift
    sleep 1.2
    grim "$OUT/$name.png"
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
    if max(abs(a - b) for a, b in zip(got, want)) > 24:
        bad.append(f"({x},{y}) is {'%02x%02x%02x' % got}, expected {hexc}")
print("      " + ("; ".join(bad) if bad else "colours as expected"))
sys.exit(1 if bad else 0)
EOF
}

# Test pictures: quadrants (red top-left, green bottom-right, blue
# elsewhere) as PNG; solid yellow as WebP; solid magenta as JPEG XL (when
# cjxl is around).
python3 - "$OUT" <<'EOF'
import sys
from PIL import Image, ImageDraw
out = sys.argv[1]
im = Image.new("RGB", (400, 400), (30, 90, 200))
d = ImageDraw.Draw(im)
d.rectangle([0, 0, 199, 199], fill=(220, 40, 40))
d.rectangle([200, 200, 399, 399], fill=(40, 200, 60))
im.save(f"{out}/quad.png")
Image.new("RGB", (300, 200), (240, 220, 30)).save(f"{out}/yellow.webp")
Image.new("RGB", (64, 64), (200, 30, 200)).save(f"{out}/magenta.png")
Image.new("RGB", (64, 64), (250, 250, 250)).save(f"{out}/white.png")
open(f"{out}/broken.png", "wb").write(b"not a picture")
EOF
JXL=""
if command -v cjxl >/dev/null; then cjxl -q 100 "$OUT/magenta.png" "$OUT/magenta.jxl" >/dev/null 2>&1 && JXL="$OUT/magenta.jxl"; fi

export XDG_RUNTIME_DIR="$OUT/run"
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
export SONOLUX_CONFIG="$OUT/config.toml"
# A fake Plasma desktop whose wallpaper is the yellow picture.
export XDG_CONFIG_HOME="$OUT/xdg-config" XDG_STATE_HOME="$OUT/xdg-state"
export XDG_CURRENT_DESKTOP=KDE
mkdir -p "$XDG_CONFIG_HOME"
cat >"$XDG_CONFIG_HOME/plasma-org.kde.plasma.desktop-appletsrc" <<EOF
[Containments][1]
lastScreen=0
wallpaperplugin=org.kde.image

[Containments][1][Wallpaper][org.kde.image][General]
Image=file://$OUT/yellow.webp
EOF
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK SONOLUX_GPU SONOLUX_SOCKET
cat >"$SONOLUX_CONFIG" <<EOF
[audio]
backend = "synthetic"
[[instance]]
name = "desktop"
anchor = "bottom"
height = "50%"
preset = "bars"
layer = "bottom"
EOF
cat >"$OUT/sway.conf" <<EOF
output HEADLESS-1 resolution 1280x720 position 0,0 bg #204060 solid_color
default_border none
EOF
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c "$OUT/sway.conf" >"$OUT/sway.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 50); do ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock >/dev/null 2>&1 && break; sleep 0.1; done
export SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock)
export WAYLAND_DISPLAY=$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-? | head -1)")
echo "== background pictures on sway: WAYLAND_DISPLAY=$WAYLAND_DISPLAY out=$OUT"

"$BIN" daemon >"$OUT/daemon.log" 2>&1 &
DAEMON=$!
PIDS+=($DAEMON)
until_field preset bars >/dev/null
# The visualizer covers y 360..720 (1280x360). Away from the bars (which
# rise from the bottom), the desktop shows through.
check "no picture: the desktop shows through" looks none 100,380=204060 1180,380=204060
"$BIN" background >"$OUT/show-none.txt"
check "sonolux background: says there is none" grep -q "desktop: no background picture" "$OUT/show-none.txt"

"$BIN" background "$OUT/quad.png" >"$OUT/set.txt" 2>&1
check "sonolux background IMAGE: says so" grep -q "desktop: .*quad.png (cover)" "$OUT/set.txt"
check "status: reports it" until_field fit cover
# Cover: 400x400 scaled 3.2x to 1280x1280, rows 144..256 of the picture show.
check "cover: fills, cropped top and bottom" looks cover \
    100,380=dc2828 1180,380=1e5ac8 100,700=1e5ac8 1180,600=28c83c
check "saved in the config file" grep -q "background_image = \".*quad.png\"" "$SONOLUX_CONFIG"

"$BIN" background --fit contain >/dev/null
check "contain: applied" until_field fit contain
# Contain: 360x360 in the middle (x 460..820), black bars at the sides.
check "contain: the whole picture, black bars" looks contain \
    100,500=000000 1200,500=000000 500,380=dc2828 780,700=28c83c
check "contain: saved" grep -q 'background_fit = "contain"' "$SONOLUX_CONFIG"
"$BIN" background --fit stretch >/dev/null
until_field fit stretch >/dev/null
check "stretch: fills, quadrants at the quarters" looks stretch \
    100,380=dc2828 1180,380=1e5ac8 100,700=1e5ac8 1180,700=28c83c
"$BIN" background --fit center >/dev/null
until_field fit center >/dev/null
# Center: actual size at x 440..840, y 340..740 (rows 20..380 show).
check "center: actual size, in the middle" looks center \
    100,500=000000 500,380=dc2828 780,700=28c83c
"$BIN" background --fit cover >/dev/null
until_field fit cover >/dev/null

"$BIN" opacity 0.5 >/dev/null
# Half of the red over the desktop's #204060 (premultiplied).
check "opacity 0.5: half the picture" looks half 100,380=7e3434
"$BIN" opacity 1 >/dev/null

"$BIN" pause >/dev/null
"$BIN" background "$OUT/yellow.webp" >/dev/null
check "WebP" until_field image "$OUT/yellow.webp"
check "while paused: the new picture shows at once" looks paused 100,380=f0dc1e 1180,380=f0dc1e
"$BIN" resume >/dev/null

"$BIN" background "$OUT/quad.png" >/dev/null
until_field image "$OUT/quad.png" >/dev/null
sleep 1
cp "$OUT/white.png" "$OUT/quad.png"
check "an edited picture file is shown again (within 10 s)" bash -c "
for i in \$(seq 1 16); do sleep 1; grim '$OUT/edited.png'
python3 -c \"
from PIL import Image
p = Image.open('$OUT/edited.png').convert('RGB').getpixel((100, 380))
raise SystemExit(0 if min(p) > 220 else 1)\" && exit 0; done; exit 1"

if [ -n "$JXL" ]; then
    "$BIN" background "$JXL" >/dev/null
    check "JPEG XL" looks jxl 100,380=c81ec8 1180,380=c81ec8
else
    echo "SKIP  JPEG XL (no cjxl to make a test picture)"
fi

"$BIN" background wallpaper >"$OUT/wallpaper.txt" 2>&1
check "wallpaper: says so" grep -q "desktop: your desktop wallpaper (cover)" "$OUT/wallpaper.txt"
check "wallpaper: the Plasma wallpaper shows" looks wallpaper 100,380=f0dc1e 1180,700=f0dc1e
check "wallpaper: saved as \"wallpaper\"" grep -q 'background_image = "wallpaper"' "$SONOLUX_CONFIG"

"$BIN" background "$OUT/missing.png" >"$OUT/missing.txt" 2>&1
CODE=$?
check "a missing file: refused (exit $CODE)" test "$CODE" != 0
check "a missing file: says why" grep -q "does not exist" "$OUT/missing.txt"
"$BIN" background "$OUT/broken.png" >"$OUT/broken.txt" 2>&1
CODE=$?
check "a broken file: refused (exit $CODE)" test "$CODE" != 0
check "a broken file: still the wallpaper" test "$(field image)" = wallpaper
# A bad file can still come from the config file: status says why.
sed -i "s|^background_image = .*|background_image = \"$OUT/broken.png\"|" "$SONOLUX_CONFIG"
"$BIN" reload >/dev/null
check "from the config: status reports the problem" bash -c "for i in \$(seq 1 30); do \"$BIN\" status --json | grep -q 'background_error\": \"cannot read' && exit 0; sleep 0.2; done; exit 1"
"$BIN" background >"$OUT/show-broken.txt"
check "sonolux background: shows the problem" grep -q "cannot show it: cannot read" "$OUT/show-broken.txt"
check "from the config: nothing drawn instead" looks broken 100,380=204060

"$BIN" background none >"$OUT/none.txt"
check "none: says so" grep -q "desktop: no background picture" "$OUT/none.txt"
check "none: the desktop shows through again" looks none-again 100,380=204060
check "none: removed from the config file" bash -c "! grep -q background_image '$SONOLUX_CONFIG'"

# Instances started on the fly keep it for the session (nothing saved).
"$BIN" start mini --mode window --preset bars >/dev/null 2>&1
until_field preset bars mini >/dev/null
"$BIN" background "$OUT/magenta.png" -i mini >"$OUT/mini.txt" 2>&1
check "a window instance: shows it" until_field image "$OUT/magenta.png" mini
check "a window instance: not saved" bash -c "! grep -q magenta '$SONOLUX_CONFIG'"
check "a window instance: the other one is unchanged" test "$(field image)" = None
check "the daemon kept running" kill -0 "$DAEMON"

echo "== background pictures: $PASS passed, $FAIL failed (logs in $OUT)"
[ "$FAIL" = 0 ]
