// Ink, composite. The "paper" look: milky water lit from above, tinted by the palette's
// light end, with soft light shafts that shimmer with the treble. The ink
// absorbs the light passing through it (Beer-Lambert), so overlapping inks
// mix subtractively into deep, rich tones, and thick ink is shaded on its
// lower side for a little volume.
#include "ink.glsl"
#include "music.glsl"

// Dark water (the default): deep water in the palette's darkest tone with
// faint light shafts, and the ink glowing in it. The glow is tone-mapped on
// its brightest channel so dense ink keeps its colour instead of going
// white, and thick ink is a little brighter on its upper side.
// The light channel (glints, slashes, bubbles) glows white with a hint of
// the palette's light end; a riser lights the water from below, higher
// and brighter as it builds.
vec3 darkWater(vec2 p, vec3 ink, float light, float wind, float above, float below) {
    float depth = 0.5 - 0.5 * p.y;
    vec3 deep = palette(0.0);
    deep *= 0.012 / max(luma(deep), 0.002);
    vec3 col = deep * mix(1.6, 0.6, depth);
    float t = uTime * 0.12;
    float sx = p.x + 0.35 * p.y;
    float shafts = (0.5 + 0.5 * sin(sx * 5.0 + t)) * (0.5 + 0.5 * sin(sx * 9.0 - 1.7 * t + 1.0));
    vec3 shaftCol = palette(0.15);
    shaftCol *= 0.02 / max(luma(shaftCol), 0.002);
    col += shaftCol * shafts * (1.0 - depth) * (0.6 + 0.6 * uTreble * (1.0 - uSilence) + 2.0 * wind);
    vec3 hot = palette(0.62);
    hot *= 0.12 / max(luma(hot), 0.002);
    col += hot * pow(wind, 0.6) * (1.0 - smoothstep(-1.0, fizzTop(wind) + 0.25, p.y));

    float m = max(ink.r, max(ink.g, ink.b));
    vec3 glow = ink * ((1.0 - exp(-m * 2.4)) / max(m, 1e-4));
    // A soft toe: the thinnest haze glows less, so the water between the
    // plumes reads as dark water.
    glow *= mix(0.45, 1.0, smoothstep(0.03, 0.3, m));
    glow *= 1.0 + 0.25 * clamp(above - below, 0.0, 1.0);
    // Ink hides the water behind it a little.
    col *= exp(-m * 0.8);
    vec3 lightCol = palette(0.92);
    lightCol = mix(vec3(1.0), lightCol / max(max(lightCol.r, max(lightCol.g, lightCol.b)), 0.05), 0.3);
    glow += lightCol * (1.0 - exp(-light * 1.3)) * 0.95;
    return col + glow * mix(1.0, 0.75, uSilence);
}

void main() {
    vec2 p = uvToP(vUv);
    vec4 d = texture(dye, vUv);
    vec3 ink = d.rgb;
    float wind = riserWind(musicAt(T_RISER));
    vec2 px = 1.5 / vec2(textureSize(dye, 0));
    float below = dot(texture(dye, vUv - vec2(0.0, px.y)).rgb, vec3(1.0 / 3.0));
    float above = dot(texture(dye, vUv + vec2(0.0, px.y)).rgb, vec3(1.0 / 3.0));
    if (!p_paper) {
        fragColor = vec4(darkWater(p, ink, d.a, wind, above, below), 1.0);
        return;
    }

    // Water: bright at the top, deep below, tinted by the palette.
    vec3 tint = palette(0.9);
    tint /= max(max(tint.r, max(tint.g, tint.b)), 0.05);
    vec3 water = mix(vec3(0.94), tint, 0.55);
    float depth = 0.5 - 0.5 * p.y;
    water *= mix(0.95, 0.38, depth * depth * (3.0 - 2.0 * depth));
    water *= mix(1.0, 0.8, uSilence);

    // Soft light shafts from the surface, swaying slowly; the treble makes
    // them shimmer a little.
    float t = uTime * 0.12;
    float sx = p.x + 0.35 * p.y;
    float shafts = (0.5 + 0.5 * sin(sx * 5.0 + t)) * (0.5 + 0.5 * sin(sx * 9.0 - 1.7 * t + 1.0));
    shafts *= (1.0 - depth) * (0.08 + 0.06 * uTreble * (1.0 - uSilence) + 0.12 * wind);
    water *= 1.0 + shafts;

    // Light (glints, slashes, bubbles) shows as fine dark specks in milky
    // water, where a glow would not show.
    vec3 col = water * exp(-ink * 1.5 - inkAbsorb(0.15) * d.a * 0.5);
    // Volume: thick ink is darker where it has ink above it (lit from top).
    col *= 1.0 - 0.15 * clamp(above - below, 0.0, 1.0);
    fragColor = vec4(col, 1.0);
}
