# Writing Sonolux presets

A **preset** is one visualization: a directory with a `preset.toml` manifest
and GLSL 3.30 shaders. Built-ins live in `presets/<id>/`; users drop their own
into `~/.local/share/sonolux/presets/<id>/` (same id = override).

This document is the contract between the engine (`sonolux-render`) and preset
authors. If the engine and this document disagree, the engine has a bug.

## Directory layout

```
presets/
  _palettes.toml        colour palettes (shared)
  _lib/*.glsl           shared include files (#include "noise.glsl")
  aurora/
    preset.toml
    main.frag
    sim.frag            (any number of passes)
```

## Manifest (`preset.toml`)

```toml
id = "aurora"                 # = directory name; lowercase, digits, dashes
name = "Aurora"
description = "Curtains of light that ripple and brighten with the music."
category = "modern"           # classic | retro | modern
tags = ["calm", "nature"]
transparent = true            # output alpha is meaningful (desktop overlay capable)
cost = "medium"               # low | medium | high

[defaults]                    # suggested look; users can override globally
palette = "aurora"            # id from _palettes.toml
bloom = 0.7                   # 0 = off; ~0.5-1.0 typical
vignette = 0.3                # opaque modes only
grain = 0.0
chromatic_aberration = 0.0

[[param]]                     # becomes `uniform float p_speed;` (auto-declared)
id = "speed"
label = "Speed"
kind = "float"                # float | int | bool | color
default = 1.0
min = 0.1
max = 3.0
step = 0.05                   # optional
description = "How fast the curtains drift"   # optional

[[buffer]]                    # offscreen target, auto-declared as `uniform sampler2D trail;` where used
id = "trail"
scale = 0.5                   # relative to output; or size = [256, 256] for a fixed grid
format = "rgba16f"            # rgba8 | rgba16f | rgba32f
filter = "linear"             # linear | nearest
wrap = "clamp"                # clamp | repeat | mirror
persistent = true             # keep between frames (feedback / simulation)

[[pass]]                      # passes run in order
name = "feedback"
fragment = "trail.frag"
target = "trail"              # draw into a buffer...
inputs = ["trail"]            # ...reading its previous frame (ping-pong)

[[pass]]                      # geometry pass: custom vertex shader, procedural vertices
name = "particles"
vertex = "particles.vert"
fragment = "particles.frag"
target = "trail"
primitive = "points"          # triangles | triangle-strip | points | lines | line-strip
vertices = 1                  # per instance
instances_param = "count"     # or instances = 4096
blend = "add"                 # none | alpha | premultiplied | add | screen | max

[[pass]]                      # last pass: no target = the output
fragment = "main.frag"
inputs = ["trail"]
```

Rules enforced by the loader: unique ids, every referenced file/buffer/param
exists, the last pass has no `target`, `vertices`/`instances` need a custom
vertex shader, `instances_param` names an `int` param, `enabled_param` names a
`bool` param.

## What the engine injects

Every shader is compiled as: `#version 330 core`, then the **prelude**, then
your file with `#include "x.glsl"` lines expanded (your preset's files first,
then `_lib/`; each file included once). Do not write `#version` yourself.

### Uniform block (all stages)

```glsl
layout(std140) uniform SonoluxFrame {
    vec2  uResolution;        // current render target size, pixels
    vec2  uOutputResolution;  // final output size, pixels
    float uTime;              // seconds since this preset became active
    float uDelta;             // seconds since previous frame
    float uMusicTime;         // music-reactive time since activation (use this for motion!)
    float uFrame;             // frames since activation
    float uBass;              // 0..1 band energies (smoothed, auto-gained)
    float uLowMid;
    float uMid;
    float uHighMid;
    float uTreble;
    float uEnergy;            // overall loudness 0..1
    float uBeat;              // 1 on a beat, decays to 0 in ~250 ms
    float uBeatCount;         // beats since start (float, whole numbers)
    float uOnset;             // onset strength 0..1
    float uBpm;               // tempo estimate, 0 if unknown
    float uSilence;           // 0 playing .. 1 silent (fade out gracefully)
    float uOpacity;           // instance opacity 0..1 (engine applies it; informational)
    float uHistoryHead;       // newest row of uHistory, as a 0..1 texture coordinate
    float uSeed;              // random 0..1, new each activation
    float uTransparent;       // 1 when drawn on a transparent desktop surface, else 0
    float uAspect;            // uResolution.x / uResolution.y
};
```

### Textures (all stages)

| Sampler | Size | Contents |
|---|---|---|
| `uSpectrum` | 512 x 1, RGBA32F | r = mono, g = left, b = right, a = falling peak; x = log frequency 30 Hz..16 kHz |
| `uWaveform` | 1024 x 1, RG32F | r = left, g = right, -1..1, zero-crossing aligned |
| `uHistory` | 512 x 256, R16F | mono spectrum history (ring buffer; use `history()`) |
| `uPalette` | 256 x 1, RGBA8 | current palette gradient (display/sRGB values) |
| `<buffer id>` | as declared | for each buffer listed in the pass's `inputs` |
| `p_<param>` | uniform | `float` / `int` / `bool` / `vec3` (color) per `[[param]]` |

### Helper functions (always available, see `_lib/` for the full list)

```glsl
float spectrum(float x);          // mono magnitude at log-frequency x in 0..1 (0 = bass)
float spectrumL(float x);  float spectrumR(float x);
float peak(float x);              // peak-hold cap
float band(float x0, float x1);   // average magnitude over [x0, x1]
float waveL(float x); float waveR(float x); float wave(float x);   // x in 0..1, -1..1
float history(float x, float age);  // age 0 = now .. 1 = ~4 s ago (256 frames)
vec3  palette(float t);           // gradient lookup, t wraps (fract)
vec2  centered(vec2 uv);          // -aspect..aspect x -1..1, origin at centre, y up
vec2  centered();                 // same, from gl_FragCoord (fragment stage)
mat2  rot(float a);
float hash11(float), hash12(vec2); vec2 hash22(vec2); vec3 hash33(vec3);
float noise(vec2), noise(vec3);   // gradient noise, -1..1
float fbm(vec2 p, int octaves);  float fbm(vec3 p, int octaves);
vec2  curl(vec2 p);               // divergence-free flow field
vec3  hsv2rgb(vec3); vec3 rgb2hsv(vec3);
vec3  cosPalette(float t, vec3 a, vec3 b, vec3 c, vec3 d);   // procedural palette
vec3  tonemap(vec3 hdr);          // ACES-style, for HDR buffers
float sdCircle(vec2 p, float r); float sdBox(vec2 p, vec2 b); float sdSegment(vec2 p, vec2 a, vec2 b);
float smin(float a, float b, float k);
const float PI, TAU;
```

### Stage I/O

* **Full-screen passes** (no `vertex`): the engine's vertex shader provides
  `in vec2 vUv;` (0..1 across the target). Use `gl_FragCoord` for pixels.
* **Geometry passes**: your vertex shader gets `gl_VertexID` (0..vertices-1),
  `gl_InstanceID`, plus `uniform int uVertexCount; uniform int uInstanceCount;`.
  Write `gl_Position` (and `gl_PointSize` for points). Declare your own
  `out`/`in` varyings.
* Fragment output is pre-declared: `out vec4 fragColor;`.

## Output conventions

* **Premultiplied alpha.** Write `fragColor = vec4(color * a, a)`. Opaque
  presets write `a = 1`.
* **Transparent presets** (`transparent = true`) must look good over *any*
  wallpaper: keep the background at alpha 0, give shapes soft alpha edges, and
  avoid big flat translucent fills. When `uTransparent == 0` (window/full-screen)
  you may add a background, but it is drawn over black either way.
* Colours are display (sRGB) values. HDR buffers may exceed 1.0; the engine's
  bloom picks up bright areas and tone-maps the result.
* The engine applies global opacity, bloom, vignette, grain, chromatic
  aberration and transitions after your last pass. Don't duplicate them.

## Making it musical (design rules)

1. **Motion from `uMusicTime`**, not `uTime`: things drift slowly in quiet
   passages and race when the music is loud. Use `uTime` only for things that
   should not react (e.g. a very slow hue drift).
2. **Bass = size/weight, mids = shape/colour, treble = sparkle/detail,
   `uBeat` = punch.** Map each to something visible and distinct.
3. **Always alive, never frantic.** At silence (`uSilence` -> 1) fade or calm
   down gracefully; at full energy, stay readable.
4. **No strobing.** Never flip large areas between dark and bright more than ~3
   times per second. Beats should *pulse* (ease out), not flash.
5. **Palette-driven colour.** Take colours from `palette()` so users can
   re-theme; hard-code only accents that define the preset's identity.
6. **Budget.** `cost = "low"`: a handful of texture reads per pixel; `medium`:
   fbm / a few dozen steps; `high`: raymarching or simulations (prefer reduced
   `scale` buffers and let the final pass upsample).

## Testing a preset

```bash
sonolux render --preset aurora --audio tools/out/test-song.wav --size 960x540 \
    --start 20 --duration 6 --fps 30 --out /tmp/aurora.mp4   # or a .png / directory
sonolux run --mode window --preset aurora     # live, with hot reload of user presets
cargo test -p sonolux-core builtin_presets_all_load
tools/check-shaders.sh                        # glslangValidator on every pass
```
