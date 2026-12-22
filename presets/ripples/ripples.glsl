// Ripples: helpers shared by the preset's passes.

// Grid aspect (the buffer is 320 x 180 = 16:9).
const float GRID_ASPECT = 16.0 / 9.0;

// Output uv (0..1) -> grid uv, cropping the grid to cover the output
// without stretching.
vec2 gridUv(vec2 uv, float outAspect) {
    vec2 s = outAspect > GRID_ASPECT ? vec2(1.0, GRID_ASPECT / outAspect) : vec2(outAspect / GRID_ASPECT, 1.0);
    return 0.5 + (uv - 0.5) * s;
}

// Pulls x (0..1 across the pool) towards the side of the stereo balance
// `bal` (-1 left .. 1 right), by `p_follow`: at full strength a sound from
// one speaker keeps to that half of the pool.
float followSound(float x, float bal) {
    float target = bal > 0.0 ? 0.5 + 0.5 * x : 0.5 * x;
    return mix(x, target, clamp(abs(bal) * p_follow, 0.0, 1.0));
}

// Where note n lands (grid uv): x by pitch, about 200 Hz to 1.5 kHz across
// the pool (where most melodies sit), so a melody runs up and down the
// water like hands on a keyboard; y is random per note.
vec2 notePos(float n) {
    float x = 0.06 + 0.88 * clamp((uNotePitch - 0.33) / 0.29, 0.0, 1.0);
    float y = 0.15 + 0.7 * hash11(n * 2.39 + 31.0 + uSeed);
    return vec2(x, y);
}

// Where hit n of a drum lands (grid uv). Each drum has its own stretch of
// the pool, low to high pitch from left to right: kick x0 = 0.1, snare
// 0.4, hi-hat 0.66, each about a quarter of the width. Hits are pulled
// towards the speaker the sound comes from; y is random per hit.
vec2 hitPos(float n, float x0, float salt) {
    float x = x0 + 0.24 * hash11(n * 3.7 + salt + uSeed);
    x = clamp(followSound(x, uBalance), 0.06, 0.94);
    float y = 0.15 + 0.7 * hash11(n * 1.618 + salt + 0.3 + uSeed);
    return vec2(x, y);
}
