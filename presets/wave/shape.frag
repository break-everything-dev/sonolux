// Wave shape: the waveform at each of the line's points (r = left or the
// mix, g = right), Gaussian-smoothed, tapered at both ends and eased in
// time. The time easing is what keeps the trace from re-shaping completely
// every frame (a whole-trace jitter that reads as flicker).
#include "wave.glsl"

// Raw waveform sample i (0..1023) for a channel (left, right or the mix).
vec2 rawSample(int i) {
    vec2 s = texelFetch(uWaveform, ivec2(clamp(i, 0, 1023), 0), 0).rg;
    return p_stereo ? s : vec2(0.5 * (s.r + s.g), 0.0);
}

// Gaussian-smoothed sample at point k. `smoothing` widens the kernel up to
// ~10 samples (sigma); it never drops below half an output pixel, so a
// small output gets a clean line instead of sub-pixel noise. Every sample
// in the kernel is read (a sparse kernel lets fine zigzags through).
vec2 smoothWave(int k) {
    float perPixel = 1024.0 / max(uOutputResolution.x, 1.0);
    float sigma = max(mix(0.35, 10.0, p_smoothing * p_smoothing), 0.5 * perPixel);
    int r = min(int(ceil(2.5 * sigma)), 32);
    float inv = -0.5 / (sigma * sigma);
    vec2 sum = vec2(0.0);
    float norm = 0.0;
    for (int o = -r; o <= r; o++) {
        float w = exp(float(o * o) * inv);
        sum += w * rawSample(k + o);
        norm += w;
    }
    return sum / norm;
}

void main() {
    int k = int(gl_FragCoord.x);
    float x = float(k) / float(CURVE_POINTS - 1);
    // Taper both ends so the line eases out of the edges of the surface.
    float taper = smoothstep(0.0, 0.07, x) * smoothstep(1.0, 0.93, x);
    vec2 now = smoothWave(k) * taper;
    now = clamp(now, -2.4, 2.4);
    vec2 prev = texelFetch(curve, ivec2(k, 0), 0).rg;
    // ~40 % of the way per frame at 60 fps (time constant ~33 ms).
    float k0 = uFrame < 0.5 ? 1.0 : 1.0 - exp(-clamp(uDelta, 0.0, 0.1) / 0.033);
    fragColor = vec4(mix(prev, now, k0), 0.0, 1.0);
}
