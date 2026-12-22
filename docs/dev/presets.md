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
thumbnail_time = 33.0         # optional: seconds into the test song for the
                              # gallery thumbnail (`sonolux render --thumbnails`)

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

[[pass]]                      # several simulation steps per frame
name = "step"
fragment = "step.frag"
target = "sim"
inputs = ["sim"]
repeat = 8                    # run 8 times in a row, ping-ponging between runs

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
`bool` param, and the [resource limits](#limits).

### Ids

| Id | Syntax | Becomes |
|---|---|---|
| preset `id` | `[a-z0-9][a-z0-9-]*`, equal to the directory name | the name users type (`sonolux preset aurora`) |
| `[[param]]` `id` | `[a-z][a-z0-9_]*` | `uniform <type> p_<id>;` (the `p_` prefix keeps it clear of GLSL names) |
| `[[buffer]]` `id` | `[a-z][a-z0-9_]*` | `uniform sampler2D <id>;` **as is** |

Because a buffer id is used verbatim as a GLSL identifier, it must also
avoid:

* **GLSL keywords and reserved words.** The usual traps are the
  innocent-looking ones: `sample`, `centroid`, `patch`, `filter`, `input`,
  `output`, `buffer`, `shared`, `smooth`, `flat`, `common`, `partition`,
  `active`, `resource`, `precise`, `invariant`, `layout`, `subroutine`
  (several are only keywords in later GLSL versions, but some drivers
  already reject them in 3.30 shaders);
* names starting with `gl_` or containing `__` (reserved by GLSL);
* GLSL built-in functions (`texture`, `mix`, `length`, `step`, `max`...);
* names from `_lib/sonolux.glsl` (`noise`, `palette`, `wave`, `spectrum`,
  `history`, `band`, `PI`, ...) and any function or variable of your own.

When such a name breaks compilation, the error ends with a `hint:` line
naming the buffer. Prefer descriptive ids such as `trail`, `sim`, `dye`.

`[[pass]]` options not shown above: `repeat = N` (1..=64, default 1) runs
the pass N times in a row each frame, exactly as N consecutive copies of
it would; a pass that reads its own target ping-pongs between runs, so
`repeat = 12` is twelve Jacobi or simulation steps. `clear` applies before
every run. Shaders see which run they are in through `uRepeatIndex` and
`uRepeatCount` (below).

## What the engine injects

Every shader is compiled as: `#version 330 core`, then the **prelude**, then
your file with `#include "x.glsl"` lines expanded (your preset's files first,
then `_lib/`; each file included once). Do not write `#version` yourself.

### Uniform block (all stages)

```glsl
layout(std140) uniform SonoluxFrame {
    vec2  uResolution;        // size of THIS PASS's target (a buffer, or the output), pixels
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
    float uAspect;            // uResolution.x / uResolution.y (this pass's target, too)
    float uMusicRate;         // how fast uMusicTime advances now (music s per real s)
    float uEnergyL;           // loudness of the left channel alone, scale of uEnergy
    float uEnergyR;           // loudness of the right channel alone
    float uBalance;           // where the sound sits: -1 left .. 0 centre/silent .. 1 right
    float uWidth;             // stereo width: 0 same signal in both .. 1 unrelated channels
    float uKick;              // kick drum pulse: 0.4..1 at a hit, decays in ~0.25 s
    float uSnare;             // snare / clap pulse, decays in ~0.3 s
    float uHat;               // hi-hat pulse, decays in ~0.1 s
    float uNote;              // note pulse (a key, a pluck, a syllable), decays in ~0.4 s
    float uNotePitch;         // pitch of the latest note, 0..1 on the spectrum's axis
    float uNoise;             // lasting noise (a riser, hiss), 0..1, rises over ~0.3 s
};
```

`uResolution` and `uAspect` describe the target of the pass being run, not
the screen: in a pass drawing into a `size = [256, 256]` buffer they are
256 x 256 and 1.0. For anything relative to the final picture (its aspect
ratio, a size in screen pixels, the `centered()` coordinates of the output)
in a buffer pass, use `uOutputResolution`.

### Textures (all stages)

| Sampler | Size | Contents |
|---|---|---|
| `uSpectrum` | 512 x 1, RGBA32F | r = mono, g = left, b = right, a = falling peak; x = log frequency 30 Hz..16 kHz |
| `uWaveform` | 1024 x 1, RGBA32F | r = left, g = right, -1..1, zero-crossing aligned; b, a = the same high-passed (roughly above 250 Hz: no bass offset) |
| `uHistory` | 512 x 256, R16F | mono spectrum history (ring buffer; use `history()`) |
| `uPalette` | 256 x 1, RGBA8 | current palette gradient (display/sRGB values) |
| `<buffer id>` | as declared | **only** in passes that list the buffer in `inputs` |
| `p_<param>` | uniform | `float` / `int` / `bool` / `vec3` (color) per `[[param]]` |

A buffer's sampler is declared only in the passes that list it in
`inputs`. Sampling it anywhere else (including a pass that only *draws*
into it, or a shared `.glsl` include used by several passes) is an
"undeclared identifier" compile error; the error message then ends with a
`hint:` line saying which pass to add it to.

Also declared in every stage: `uniform int uRepeatIndex;` (0-based run of
a `repeat`ed pass) and `uniform int uRepeatCount;` (its `repeat`, 1 for
ordinary passes).

### Helper functions (always available, see `_lib/` for the full list)

```glsl
float spectrum(float x);          // mono magnitude at log-frequency x in 0..1 (0 = bass)
float spectrumL(float x);  float spectrumR(float x);
float peak(float x);              // peak-hold cap
float band(float x0, float x1);   // average magnitude over [x0, x1]
float bandL(float x0, float x1);  float bandR(float x0, float x1);  // the same per channel
float balanceAt(float x);         // -1 left .. 1 right for log-frequency x (display levels)
float waveL(float x); float waveR(float x); float wave(float x);   // x in 0..1, -1..1
float waveHL(float x); float waveHR(float x); float waveH(float x); // high-passed (no bass), quieter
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


Also available (do not redefine these names):

```glsl
float luma(vec3 c);                       // Rec. 709 luminance
float remap(float x, float a, float b, float c, float d);
float saturate(float x); vec3 saturate(vec3 x);
float easeOutCubic(float x); float easeInOutCubic(float x);
vec3  noiseGrad(vec2 p);                  // (noise, d/dx, d/dy), analytic
float sdRoundBox(vec2 p, vec2 b, float r);   // b = half size, r = corner radius
float glowFalloff(float d, float r);      // 1 at d = 0, soft 1/(1+(d/r)^2) tail
// fragment stage only:
float aaFill(float d);                    // anti-aliased inside test for an SDF (1 px edge)
float aastep(float edge, float x);        // anti-aliased step
```

`_lib/edge.glsl` (include it with `#include "edge.glsl"`) has the layout the
edge visualizations share: `framePoint(u)` and `frameU(q)` place things a
quarter of the frame per edge, `edgeNearest(px, res)`, `edgePoint(t, res)`
and `edgeMirror(t, res)` work in even steps of the perimeter, and
`frameFrequency(q)` / `frameLevel(q, stereo)` give a frame point's
frequency (bass along the bottom, treble along the top) and level (from
the speaker on its side). In a pass drawing into a buffer, pass
`uOutputResolution` as `res`.

Notes: `palette(t)` uses `t` as is inside 0..1 (so `palette(1.0)` is the last
colour) and wraps with `fract` outside it. Hashes are integer-based and give
the same values on every GPU. Helpers that need `gl_FragCoord` or derivatives
(`centered()`, `aaFill`, `aastep`) exist only in fragment shaders.

### Stage I/O

* **Full-screen passes** (no `vertex`): the engine's vertex shader provides
  `in vec2 vUv;` (0..1 across the target). Use `gl_FragCoord` for pixels.
* **Geometry passes**: your vertex shader gets `gl_VertexID` (0..vertices-1),
  `gl_InstanceID`, plus `uniform int uVertexCount; uniform int uInstanceCount;`.
  Write `gl_Position` (and `gl_PointSize` for points). Declare your own
  `out`/`in` varyings.
* Fragment output is pre-declared: `out vec4 fragColor;`.

## Engine details (precise semantics)

* **Prelude defines**: `SONOLUX`, plus `SONOLUX_VERTEX` or `SONOLUX_FRAGMENT`
  for the stage being compiled.
* **Per-pass uniforms**: `uResolution` and `uAspect` describe the target of
  the *current pass* (a buffer's size, or the preset output).
  `uOutputResolution` is the size of the preset's output, which is the surface
  size times the user's `render_scale`. Buffer `scale` is relative to that.
* **Time**: `uTime`, `uMusicTime` and `uFrame` start at 0 on the first frame
  the preset renders. `uHistory` advances at 60 rows per second whatever the
  frame rate, so `history(x, 1.0)` is always about 4.3 s ago.
* **`uMusicRate`** is the current speed of `uMusicTime` (music seconds per
  real second; about 0.3 when calm, 2 or more when the music is intense),
  smoothed over about 0.25 s. Presets that integrate their own phases in a
  persistent buffer should advance them by `uMusicRate * uDelta * speed`
  rather than computing `uMusicTime * speed`: changing `speed` (a
  parameter) then changes the pace without the phase jumping.
* **Stereo**: `uBalance` compares the channels' RMS amplitudes, `(R - L) /
  (R + L)`, so a sound panned with a linear pan law reads as its pan
  position (hard left = -1); it is smoothed over about 40 ms, enough to
  follow a sound bouncing between the ears. `uWidth` is `1 - correlation`
  of the channels (0 for mono or a centred sound, about 1 for unrelated
  ones; a sound on one side only has width 0). Both rest at 0 in silence and
  for mono sources. `balanceAt(x)` compares the display levels of one
  frequency, which are roughly decibels, so a partly panned sound reads
  smaller there than in `uBalance`. Smooth `uBalance` further in a
  persistent buffer before moving anything large with it (Hyperspace steers
  over 0.6 s).
* **Drums**: `uKick`, `uSnare` and `uHat` jump to 0.4..1 (louder hits
  higher) within about 10 ms of a hit and decay quickly. Every hit raises
  the pulse by at least 0.5 (or to 1), so find hits as a jump of more than
  0.2 since the previous frame (true at 30 fps or more) (as `presets/ripples/drums.frag` does), even a
  soft hit right after a loud one. They are computed from flux at
  35-150 Hz, a noisy rise across 1.2-5 kHz and one across 7-16 kHz. They
  need no tempo, so they also follow fills and broken beats, unlike
  `uBeat`, which follows the main pulse and skips off-grid onsets. A bass
  note can count as a kick. Give each a distinct, immediate response (the
  kick punches the main shape, the snare flashes, hats sparkle) and keep
  motion that does not follow the music slow, so the hits stand out.
* **Notes and noise**: `uNote` jumps at each new note (a sharp rise of a few
  harmonics between 180 Hz and 5 kHz: a piano key, a pluck, a sung
  syllable) and `uNotePitch` gives its pitch where `spectrum()` would, so
  `spectrum(uNotePitch)` is that note's level. Drums and beats leave
  melodies invisible; notes fill that gap, so give them a gentler response
  of their own, placed or coloured by pitch. `uNoise` follows noise that
  lasts (a riser into a drop, hiss, rain-like textures) and stays low under
  drums, so swells can build up visibly.
* **Long sessions**: `uTime` and `uMusicTime` are 32-bit floats. They
  resolve about 1 ms after 3 hours, but `sin(uTime * 50.0)` visibly steps
  after a day. So once either reaches 3 hours (`RenderSettings::
  refresh_after`), the engine re-activates the same preset with a 4 s
  cross-fade: parameters, palette and `uSeed` are kept, and the fresh copy's
  times and `uFrame` start again at 0 (persistent buffers start empty, as on
  any activation). In buffers, keep integrated phases wrapped
  (`mod(phase, TAU)`) so they never lose precision either.
* **Clears**: default clears happen once per frame, before the *first* pass
  that draws into a target. The output and non-persistent buffers start
  transparent black, and later passes draw on top (with their blend mode).
  Persistent buffers are never cleared by default. An explicit `clear` clears
  before that pass every frame.
* **Feedback / ping-pong**: a pass that targets buffer `b` *and* lists `b` in
  `inputs` reads the previous contents and writes a second texture; the
  two swap afterwards (after every run of a `repeat`ed pass). A pass that writes `b` without reading it draws onto
  `b`'s current contents. Any pass reading `b` sees its newest contents.
  Persistent buffers survive resizes (contents are rescaled).
* **Geometry passes**: defaults are `vertices = 3` and `instances = 1`;
  counts from `instances_param` are clamped to 0..1048576, and further so
  that `vertices × instances` stays within the per-draw limit (see
  [Limits](#limits)). There is no depth
  buffer and no face culling. `lines`/`line-strip` are 1 px wide (core
  profile); draw thick lines as triangle strips.
* **Blend modes** (all colours are premultiplied):
  `alpha` = straight-alpha over (`src.rgb * src.a + dst * (1 - src.a)`),
  `premultiplied` = `src + dst * (1 - src.a)`, `add` = `src + dst`,
  `screen` = `src + dst * (1 - src)`, `max` = per-channel maximum.
* **Inputs**: up to 12 buffers per pass (texture units 4..15; 0..3 are the
  audio and palette textures).
* **Bloom** picks up colours brighter than about 0.55 (soft knee), so bright
  saturated light glows a little and HDR values above 1 glow strongly.
  The final composite keeps values below 0.8 unchanged and rolls off brighter
  ones smoothly (very bright light drifts towards white).
* **Transparent surfaces**: the engine raises output alpha wherever bloom adds
  light (`alpha >= max(r, g, b)`), so glow stays visible over any wallpaper.
* **Errors** name the preset, the pass and the file, with `file:line`
  locations mapped through `#include`s.

## Limits

Presets are shared and downloaded, so the loader treats them as untrusted
and rejects anything that could stall the GPU or exhaust video memory, with
an error naming the preset and the pass. The limits are generous: the
largest built-in uses well under a tenth of each.

| What | Limit |
|---|---|
| `[[pass]]` entries | 32 |
| `repeat` of one pass | 1..=64 |
| pass runs per frame (every `repeat`, summed) | 128 |
| `[[buffer]]` entries | 16 |
| `vertices` (per instance) | 4 194 304 (2^22) |
| `instances`, and values of an `instances_param` | 1 048 576 (2^20) |
| `vertices × instances` of one draw | 16 777 216 (2^24) |
| vertex shader runs per frame (`vertices × instances × repeat`, summed, `instances_param` at its `max`) | 67 108 864 (2^26) |
| memory of all buffers at a 3840x2160 output (`render_scale` 1, ping-pong buffers count twice) | 512 MiB |
| one shader file | 1 MiB |

At run time the renderer also refuses buffers that would need more than
2 GiB at the real output size (an 8K screen with `render_scale = 2`, say),
and clamps instance counts from parameters to the per-draw limit.
`sonolux_core::preset::limits` has the constants.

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
3. **Every audible change shows.** Each drum in its own way (`uKick`,
   `uSnare`, `uHat`), melody notes (`uNote`, placed or coloured by
   `uNotePitch`), swells (`uNoise`), sections (`uEnergy`). A drumless
   passage where nothing reacts reads as broken.
4. **Hits make the visual do its own thing.** A beat should change the
   preset's structure (a fractal bursts, a stone drops); a glow alone does
   not read as a response. Glow on top for big hits is welcome.
5. **Keep the character.** Calming everything so the hits stand out can
   leave a preset dull; slow only the motion that does not follow the music.
6. **Always alive, never frantic.** At silence (`uSilence` -> 1) fade or calm
   down gracefully; at full energy, stay readable.
7. **No strobing.** Never flip large areas between dark and bright more than ~3
   times per second. Beats should *pulse* (ease out), not flash.
8. **Palette-driven colour.** Take colours from `palette()` so users can
   re-theme; hard-code only accents that define the preset's identity.
9. **Budget.** `cost = "low"`: a handful of texture reads per pixel; `medium`:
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

While writing a preset, the preview tool renders it at chosen song times with
deterministic audio analysis. It reads presets from `./presets` (no rebuild
needed after editing) and writes one PNG per time plus `strip.png`;
`--transparent` shows the result over a checkerboard and a photo-like
wallpaper so alpha problems are obvious:

```bash
python3 tools/gen_test_song.py      # once
cargo run -p sonolux-render --example preview -- --preset aurora \
    --audio tools/out/test-song.wav --times 4,14,25.5,33,38.5,43.5,47 \
    --size 640x360 --out /tmp/preview-aurora/ [--transparent] \
    [--param speed=1.5] [--palette ocean] [--bloom 0]
cargo run -p sonolux-render --example preview -- --dump-shaders /tmp/shaders --preset aurora
```

Each capture line prints the analysed audio (energy, bass, beat...) for that time.

Both tools fail (non-zero exit) when the named preset does not load, and
print why (the manifest or validation error). `--dump-shaders` without
`--preset` and `tools/check-shaders.sh` also fail when *any* preset in the
directory fails to load, or when no shader file was written at all.

## Reviewing a change: can you see the music?

`tools/review_packet.py` turns renders of the test song into a packet that
shows what a preset does at each musical event, for a reviewer who cannot
watch the video with its sound: a timeline of how much the picture changes
per frame with every kick, snare, hi-hat, note and the riser drawn under it,
frame strips around a moment in each part of the song, an overview, and
response numbers per kind of event. Render each version over the first 42 s
(add `@1` to a video from a build before frames were timed to their music):

```bash
python3 tools/gen_test_song.py --rate 48000 --out tools/out/test-song.wav  # also writes test-song.json with every event
sonolux render --preset ripples --audio tools/out/test-song.wav --duration 42 \
    --fps 30 --size 640x360 --gpu software --out tools/out/ripples-new.mp4
tools/review_packet.py --markers tools/out/test-song.json \
    --video A=tools/out/ripples-new.mp4 --video B=tools/out/ripples-main.mp4 \
    --out tools/out/review-ripples/
```

The `visual-reviewer` agent (`.claude/agents/visual-reviewer.md`) reads such a
packet and reviews the preset as an ordinary viewer would: does every
audible change show, do hits make the visual do its own thing, did it keep
its character. Give it neutral labels so it does not know which version is
new. It cannot judge smoothness, timing feel or real music with vocals, so a
person still watches the result live before a change ships.
