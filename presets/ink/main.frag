// Ink, composite: milky water lit from above, tinted by the palette's
// light end, with soft light shafts that shimmer with the treble. The ink
// absorbs the light passing through it (Beer-Lambert), so overlapping inks
// mix subtractively into deep, rich tones, and thick ink is shaded on its
// lower side for a little volume.
#include "ink.glsl"

void main() {
    vec2 p = uvToP(vUv);
    vec3 ink = texture(dye, vUv).rgb;
    vec2 px = 1.5 / vec2(textureSize(dye, 0));
    float below = dot(texture(dye, vUv - vec2(0.0, px.y)).rgb, vec3(1.0 / 3.0));
    float above = dot(texture(dye, vUv + vec2(0.0, px.y)).rgb, vec3(1.0 / 3.0));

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
    shafts *= (1.0 - depth) * (0.08 + 0.06 * uTreble * (1.0 - uSilence));
    water *= 1.0 + shafts;

    vec3 col = water * exp(-ink * 1.5);
    // Volume: thick ink is darker where it has ink above it (lit from top).
    col *= 1.0 - 0.15 * clamp(above - below, 0.0, 1.0);
    fragColor = vec4(col, 1.0);
}
