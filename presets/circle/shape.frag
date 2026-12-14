// Ring shape: the waveform at each of the ring's points, for both
// channels. Each value is the smoothed waveform minus a wide local mean
// (a gentle high-pass), so bass can't push the ring off-centre; the
// bass instead swells the radius (see ringGeom). The buffer isn't
// periodic, so the start cross-fades into a stretch from the end and the
// ring closes without a seam. A little smoothing in time calms jitter.
#include "circle.glsl"

// One channel (or the mix) of the smoothed waveform at x (0..1 across it).
float sampleAt(float x, bool left, bool mixDown) {
    vec2 s = texture(smoothed, vec2((clamp(x, 0.0, 1.0) * 1023.0 + 0.5) / 1024.0, 0.5)).rg;
    if (mixDown) {
        return 0.5 * (s.r + s.g);
    }
    return left ? s.r : s.g;
}

// High-passed sample at x (0..1 across the buffer).
float shaped(float x, bool left, bool mixDown) {
    const float S = 1.0 / 1024.0;
    // Wide mean: sigma ~48 samples, taps every 4 samples. The smoothing
    // pass has already removed what this stride could alias.
    float wide = 0.0;
    float wn = 0.0;
    for (int k = -24; k <= 24; k++) {
        float o = float(k) * 4.0;
        float w = exp(-0.5 * o * o / (48.0 * 48.0));
        wide += w * sampleAt(x + o * S, left, mixDown);
        wn += w;
    }
    return sampleAt(x, left, mixDown) - 0.85 * wide / wn;
}

float looped(float x, bool left, bool mixDown) {
    const float O = 0.12;
    // Keep the wide window inside the buffer.
    const float M = 0.1;
    float t = fract(x) * (1.0 - O);
    float a = smoothstep(0.0, O, t);
    float u0 = mix(M, 1.0 - M, t);
    float u1 = mix(M, 1.0 - M, t + 1.0 - O);
    return mix(shaped(u1, left, mixDown), shaped(u0, left, mixDown), a);
}

void main() {
    int k = int(gl_FragCoord.x);
    float x = float(k) / float(RING_POINTS);
    bool mixDown = !p_stereo;
    vec2 v = vec2(looped(x, true, mixDown), looped(x, false, mixDown));
    vec4 prev = texelFetch(shape, ivec2(k, 0), 0);
    float dt = clamp(uDelta, 0.0, 0.1);
    // The high-pass leaves the mids and highs, which are quieter than the
    // bass the waveform was normalised to: lift them back up.
    v *= 2.0;
    vec2 s = mix(prev.rg, v, 1.0 - exp(-dt * 30.0));
    fragColor = vec4(s, 0.0, 1.0);
}
