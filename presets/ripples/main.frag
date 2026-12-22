// Ripples, composite: a pool at night seen from above. The surface is
// read with a smooth cubic filter; through it we see the pool floor,
// refracted by the slopes and lit by caustics (light focused where the
// surface curves), and on it the reflection of the sky with a moon whose
// image breaks into glittering pieces as the ripples pass. Mids shift the
// light's colour; energy brightens the caustics and each snare flashes them;
// hi-hats make the glints on the rings sparkle.
#include "ripples.glsl"

// Cubic B-spline sample from 4 bilinear taps.
vec4 sampleCubic(vec2 uv) {
    vec2 size = vec2(textureSize(surface, 0));
    vec2 st = uv * size - 0.5;
    vec2 i = floor(st);
    vec2 f = st - i;
    vec2 f2 = f * f;
    vec2 f3 = f2 * f;
    vec2 w0 = (1.0 - 3.0 * f + 3.0 * f2 - f3) / 6.0;
    vec2 w1 = (4.0 - 6.0 * f2 + 3.0 * f3) / 6.0;
    vec2 w2 = (1.0 + 3.0 * f + 3.0 * f2 - 3.0 * f3) / 6.0;
    vec2 w3 = f3 / 6.0;
    vec2 g0 = w0 + w1;
    vec2 g1 = w2 + w3;
    vec2 h0 = (i - 0.5 + w1 / g0) / size;
    vec2 h1 = (i + 1.5 + w3 / g1) / size;
    vec4 a = texture(surface, vec2(h0.x, h0.y));
    vec4 b = texture(surface, vec2(h1.x, h0.y));
    vec4 c = texture(surface, vec2(h0.x, h1.y));
    vec4 d = texture(surface, vec2(h1.x, h1.y));
    return g0.y * (g0.x * a + g1.x * b) + g1.y * (g0.x * c + g1.x * d);
}

void main() {
    vec2 g = gridUv(vUv, uAspect);
    vec2 texel = 1.0 / vec2(textureSize(surface, 0));
    // Slopes and curvature from a blurred surface: the four neighbour reads
    // sit two texels away and are averaged into the slope as well, so the
    // caustics follow the waves rather than single-texel noise.
    vec4 s = sampleCubic(g);
    vec4 sx1 = sampleCubic(g + vec2(2.0 * texel.x, 0.0));
    vec4 sx0 = sampleCubic(g - vec2(2.0 * texel.x, 0.0));
    vec4 sy1 = sampleCubic(g + vec2(0.0, 2.0 * texel.y));
    vec4 sy0 = sampleCubic(g - vec2(0.0, 2.0 * texel.y));
    vec2 slope = 0.5 * s.ba + 0.125 * (sx1.ba + sx0.ba + sy1.ba + sy0.ba);
    float curv = (sx1.b - sx0.b + sy1.a - sy0.a) * 0.25;
    float alive = 1.0 - uSilence;
    vec2 p = centered(vUv);

    // Pool floor, refracted: soft stony pattern in the palette's deep tones.
    vec2 fp = p - slope * 1.6;
    float stone = 0.5 + 0.35 * noise(fp * 5.0) + 0.08 * noise(fp * 11.0);
    vec3 floorCol = mix(palette(0.14), palette(0.34), stone);

    // Caustics: light focuses under crests, spreads under troughs.
    float focus = clamp(1.0 - curv * 9.0, 0.0, 3.0);
    focus *= focus;
    // Caustic light from the palette's top 20 %, shifted by the mids.
    vec3 light = palette(clamp(0.8 + 0.2 * uMid, 0.0, 1.0));
    float level = mix(0.25, 0.55 + 0.45 * uEnergy, alive) * (1.0 + 1.4 * uSnare);
    vec3 col = floorCol * (0.5 + 0.6 * focus * level) + light * max(focus - 1.0, 0.0) * 0.35 * level;

    // Sky reflection: brighter towards the moon, broken by the slopes.
    vec2 moon = vec2(0.45 * uAspect, 0.42);
    vec2 q = p + slope * 9.0;
    float dm = length(q - moon);
    vec3 sky = palette(0.2) * 0.35 + palette(0.6) * 0.25 * exp(-dm * 1.2);
    float fres = 0.18 + 0.5 * clamp(length(slope) * 6.0, 0.0, 1.0);
    col = mix(col, sky, fres * 0.5);

    // The moon's image and its glitter.
    vec3 moonCol = mix(vec3(1.0), palette(0.95), 0.35);
    float disc = smoothstep(0.075, 0.06, dm);
    float halo = exp(-dm * dm * 18.0) * 0.35;
    col += moonCol * (disc * 1.3 + halo) * p_moon;

    // Moonlight glints on the ring crests: a tight specular highlight from
    // the moon's direction, so drops sparkle as their rings spread.
    vec3 n = normalize(vec3(-slope * 14.0, 1.0));
    vec3 toMoon = normalize(vec3(moon - p, 1.2));
    vec3 hv = normalize(toMoon + vec3(0.0, 0.0, 1.0));
    float glint = pow(max(dot(n, hv), 0.0), 160.0) * smoothstep(0.03, 0.08, length(slope));
    col += mix(palette(0.95), vec3(1.0), 0.3) * glint * (0.6 + 1.2 * uHat) * mix(1.0, 0.4, uSilence) * p_moon;

    // Each note lights the water where its pebble fell, coloured by pitch,
    // so a melody reads as keys lighting up, not just more rings.
    vec2 np = notePos(texelFetch(drums, ivec2(3, 0), 0).r);
    vec2 dn = (gridUv(vUv, uAspect) - np) * vec2(GRID_ASPECT, 1.0);
    float keyGlow = exp(-dot(dn, dn) / 0.003) * uNote;
    col += mix(palette(0.4 + 0.55 * np.x), vec3(1.0), 0.35) * keyGlow * 1.1;

    fragColor = vec4(col, 1.0);
}
