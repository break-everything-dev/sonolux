# Writing your own visualizations

A Sonolux visualization (a **preset**) is a folder with a small manifest, `preset.toml`, and one or more GLSL fragment shaders. If you have ever written a shader on Shadertoy, you will feel at home; Sonolux hands your shader the music as a handful of numbers and textures, and takes care of everything else (windows, colour palettes, glow, fading, transparency).

This page is the friendly tour. The precise contract (every uniform, every manifest field, blend modes, buffers, multi-pass feedback) lives in the developer document, which is the reference to keep open while you work: [`docs/dev/presets.md`](dev/presets.md). We do not repeat it here, so it cannot go stale in two places.

## Where presets live

Put each preset in its own folder under your user presets directory:

```text
~/.local/share/sonolux/presets/
    my-preset/
        preset.toml
        main.frag
```

The folder name must equal the preset's `id`. A preset with the same id as a built-in one **replaces** it, which is a good way to tweak one. The built-in presets are the best examples: they live in the repository's `presets/` folder, and the whole gallery is written with this system.

## A first preset in two files

`preset.toml`:

```toml
id = "pulse-dot"
name = "Pulse Dot"
description = "A glowing dot that swells with the bass and brightens on every beat."
category = "modern"            # classic | retro | modern
tags = ["minimal", "desktop"]
transparent = true             # the background is see-through: usable as a desktop layer
cost = "low"                   # low | medium | high

[defaults]
palette = "synthwave"          # any id from `sonolux list palettes`
bloom = 0.6

[[param]]                      # becomes the uniform `p_size`
id = "size"
label = "Size"
kind = "float"
default = 0.35
min = 0.1
max = 0.8
step = 0.01
description = "Base radius of the dot"

[[pass]]
name = "main"
fragment = "main.frag"
```

`main.frag`:

```glsl
// Output is premultiplied alpha; the background stays transparent (alpha 0).
void main() {
    vec2 p = centered();                                   // -aspect..aspect by -1..1
    float r = p_size * (0.6 + 0.8 * uBass + 0.15 * uBeat); // bass = size, beat = punch
    float d = sdCircle(p, r);
    float glow = glowFalloff(max(d, 0.0), 0.15);
    vec3 col = palette(fract(uMusicTime * 0.05 + length(p)));
    float a = max(aaFill(d), glow * 0.6) * (1.0 - uSilence);
    fragColor = vec4(col * a, a);
}
```

That is a complete preset. There is no `#version` line and no uniform declarations: Sonolux adds them. Notice the ingredients:

* `uBass`, `uBeat`, `uSilence` and friends are the music (`uBeat` jumps to 1 on a beat and eases back; `uSilence` rises to 1 when the music stops, so you can fade out gracefully).
* `uKick`, `uSnare` and `uHat` jump at each kick, snare and hi-hat hit and fade quickly. Giving each its own response (the kick punches, the snare flashes, hats sparkle) is the surest way to make people *see* the music.
* `uNote` jumps at each note of a melody (a piano key, a pluck, a sung syllable) and `uNotePitch` says where that note sits on the spectrum's axis (0 low to 1 high). `uNoise` rises with noise that lasts, such as the riser before a drop. Use them so quiet, drumless passages show too.
* `uMusicTime` is a clock that runs fast in loud music and slow in quiet parts. Use it for motion instead of the wall clock and your visualization breathes with the song.
* `palette(t)` takes colours from the user's current palette, so people can recolour your work with `sonolux palette ocean`.
* `p_size` is your own parameter, automatically exposed to `sonolux param size 0.5`, to the gallery's *Tune* page and to `[presets.pulse-dot]` in the config.

## The edit-and-see loop

Run it in a window with automatic reloading, and keep it on screen while you edit:

```console
$ sonolux run --mode window --preset pulse-dot --watch
```

Every time you save a file, the preset reloads. Shader errors name the preset, the pass and the file with line numbers. No music? add `--audio-backend synthetic`.

To check that a preset loads at all (including from a script or CI), render a still:

```console
$ sonolux render --preset pulse-dot --start 33 --transparent --out dot.png
```

With the daemon running, `sonolux reload --presets-only` picks up new folders and edited shaders.

## Design rules that make a visualization feel good

The full list is in [`docs/dev/presets.md`](dev/presets.md#making-it-musical-design-rules). The short version:

1. **Drive motion with `uMusicTime`**, not `uTime`.
2. **Bass is size and weight, mids are shape and colour, treble is sparkle, beats are punch.**
3. **Always alive, never frantic**: calm at silence, readable at full volume.
4. **No strobing.** Do not flip large areas between dark and bright more than about three times a second. Pulse and ease out instead.
5. **Take colours from `palette()`** so they can be re-themed.
6. **Be honest about `cost`**, and prefer lower-resolution buffers for heavy effects.
7. **Transparent presets must look good over any wallpaper**: keep the background at alpha 0 and use soft edges.

## Sharing

A preset is just a folder, so zip it and send it. If you would like it in the box, send a pull request; see {doc}`contributing`. Presets in this repository are MIT-licensed, so please only contribute work that is yours, and never copy shaders from sources that are not compatible with that licence.
