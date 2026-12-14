// Warp Bloom, feedback pass. Last frame's light is pulled through a warp
// field and faded, so everything bright leaves a bending trail. The field is
// a blend of four modes that take turns as the music plays (a breathing
// zoom with a radial ripple, a vortex, a lattice of eddies and a pull
// towards a wandering point); energy sets how hard it bends, beats add an
// eased outward punch. A stereo waveform, drawn as two lines turning slowly
// across the screen, is torn into ribbons of light by the field.
#include "warp.glsl"

// Blend weights of the four modes: each rises and falls on its own slow
// cycle, sharpened so that usually one or two dominate.
vec4 modeWeights(float t) {
    vec4 w = 0.5 + 0.5 * sin(vec4(0.0, 1.7, 3.4, 5.1) + t * vec4(0.051, 0.043, 0.037, 0.061));
    w = w * w * w;
    return w / max(w.x + w.y + w.z + w.w, 1e-3);
}

void main() {
    float dt = frameScale();
    float t = uMusicTime;
    float alive = 1.0 - uSilence;
    vec2 p = centered(vUv);
    float r = length(p);
    vec4 m = modeWeights(t);

    // Displacement per frame: light at p moves by d (so we sample p - d).
    vec2 d = m.x * p * (0.016 + 0.014 * sin(r * 9.0 - 2.0 * t));
    d += m.y * vec2(-p.y, p.x) * 0.06 / (0.25 + r);
    d += m.z * 0.028 * vec2(sin(p.y * 5.0 + 1.3 * t), sin(p.x * 5.0 - 1.1 * t));
    vec2 c = 0.45 * vec2(sin(0.13 * t) * uAspect, cos(0.11 * t));
    d -= m.w * (p - c) * 0.02;
    // A little curl always, so no mode is ever perfectly straight.
    d += 0.008 * curl(p * 1.4 + vec2(0.05 * t, -0.04 * t));
    float strength = p_warp * (0.35 + 1.1 * uEnergy) * mix(1.0, 0.3, uSilence);
    d = d * strength + p * 0.012 * uBeat * alive;

    vec2 uv = toUv(p - d * dt);
    // One filtered tap: the trails stay crisp streaks of light, not smoke.
    vec3 prev = texture(trail, uv).rgb;
    float halfLife = mix(0.12, 1.0, p_trails * p_trails);
    // Decay towards black: proportionally, plus a small constant amount.
    // The constant part clears the faint haze that old trails leave (so the
    // light has dark space to glow against) and, because it takes the same
    // from every channel, it pulls overlapping cyan and orange apart again
    // instead of letting them settle into beige.
    prev *= exp2(-uDelta / halfLife);
    prev = max(prev - 0.0008 * dt, 0.0);
    // The pull mode squeezes light together (the field converges), which
    // would pile it up into a white blob; dim it by the squeeze instead.
    prev *= max(1.0 - 2.0 * 0.02 * m.w * strength * dt, 0.5);

    // Stereo waveform: two lines, left above and right below, slowly turning.
    vec2 q = rot(0.19 * t + 0.8 * sin(0.05 * t)) * p;
    float x = clamp(q.x / (2.2 * uAspect) + 0.5, 0.0, 1.0);
    float taper = smoothstep(0.0, 0.15, x) * smoothstep(1.0, 0.85, x);
    // Line width in screen units, so the look does not depend on the
    // resolution. Below about a pixel the line is widened to stay smooth
    // and dimmed by the same factor, which keeps the light it adds constant.
    const float W0 = 0.0055;
    float w = max(W0, 2.4 / uResolution.y);
    float amp = 0.22 * (0.5 + 0.5 * uEnergy) * taper;
    float dl = (q.y - 0.22 - amp * waveL(x)) / w;
    float dr = (q.y + 0.22 - amp * waveR(x)) / w;
    float level = 0.5 * (0.45 + uEnergy) * alive * (W0 / w);
    // The lines take contrasting colours from the palette's bright half
    // (with the default palette: cyan above, red below, now and then gold).
    float hl = 0.5 + 0.04 * sin(0.05 * uTime + 0.02 * t);
    float swing = 0.5 + 0.5 * sin(0.04 * uTime + 0.03 * t + 2.0);
    float hr = mix(0.78, 0.98, swing * swing * swing);
    vec3 light = palette(hl) * exp(-dl * dl) * level + palette(hr) * exp(-dr * dr) * level;

    // New light replaces rather than adds where it is brighter than a trail
    // of another colour, so crossing lines keep their hue instead of
    // averaging with the trail beneath into grey.
    vec3 fresh = light * dt;
    float over = smoothstep(0.0, 0.5, luma(fresh) / max(luma(prev), 1e-3) - 0.5);
    vec3 col = clamp(prev * (1.0 - 0.6 * over) + fresh, 0.0, 8.0);
    fragColor = vec4(col, 1.0);
}
