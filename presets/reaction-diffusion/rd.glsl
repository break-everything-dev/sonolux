// Reaction Diffusion: helpers shared by the preset's passes.

// Grid aspect (the buffer is 384 x 216 = 16:9).
const float GRID_ASPECT = 16.0 / 9.0;

// Simulation steps per frame (the react pass's `repeat` in preset.toml).
#define STEPS float(uRepeatCount)

// Where the beat with index `n` plants its seed, in 0..1 grid coordinates.
vec2 seedPos(float n) {
    return vec2(0.08, 0.1) + 0.84 * hash22(vec2(n * 1.618 + uSeed * 37.0, 4.2));
}

// Output uv (0..1) -> grid uv, cropping the grid to cover the output
// without stretching.
vec2 gridUv(vec2 uv, float outAspect) {
    vec2 s = outAspect > GRID_ASPECT ? vec2(1.0, GRID_ASPECT / outAspect) : vec2(outAspect / GRID_ASPECT, 1.0);
    return 0.5 + (uv - 0.5) * s;
}
