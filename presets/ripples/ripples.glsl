// Ripples: helpers shared by the preset's passes.

// Grid aspect (the buffer is 320 x 180 = 16:9).
const float GRID_ASPECT = 16.0 / 9.0;

// Output uv (0..1) -> grid uv, cropping the grid to cover the output
// without stretching.
vec2 gridUv(vec2 uv, float outAspect) {
    vec2 s = outAspect > GRID_ASPECT ? vec2(1.0, GRID_ASPECT / outAspect) : vec2(outAspect / GRID_ASPECT, 1.0);
    return 0.5 + (uv - 0.5) * s;
}

// Spectral centroid, 0 (bass-heavy) .. 1 (bright), from 8 taps.
float spectralCentroid() {
    float sum = 0.0;
    float wsum = 0.0;
    for (int i = 0; i < 8; i++) {
        float x = (float(i) + 0.5) / 8.0;
        float m = spectrum(x);
        sum += m * x;
        wsum += m;
    }
    return wsum > 1e-4 ? sum / wsum : 0.5;
}

// Pulls x (0..1 across the pool) towards the side of the stereo balance
// `bal` (-1 left .. 1 right), by `p_follow`: at full strength a sound from
// one speaker keeps to that half of the pool.
float followSound(float x, float bal) {
    float target = bal > 0.0 ? 0.5 + 0.5 * x : 0.5 * x;
    return mix(x, target, clamp(abs(bal) * p_follow, 0.0, 1.0));
}

// Where the beat with index n drops its stone (grid uv): x follows the
// pitch (bass to the left, treble to the right), pulled towards the speaker
// the sound comes from; y is random per beat.
vec2 dropPos(float n) {
    float x = 0.12 + 0.76 * clamp((spectralCentroid() - 0.15) / 0.5, 0.0, 1.0);
    x = clamp(followSound(x + 0.1 * (hash11(n * 3.7 + uSeed) - 0.5), uBalance), 0.08, 0.92);
    float y = 0.15 + 0.7 * hash11(n * 1.618 + 0.3 + uSeed);
    return vec2(x, y);
}
