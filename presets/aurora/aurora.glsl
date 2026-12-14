// Shared by the aurora passes: camera, 1D noise and the smoothed audio.

// Screen height of the horizon in centred coordinates (-1 bottom .. 1 top).
// Over a transparent desktop the lights rise from near the bottom edge.
float horizonY() {
    return uTransparent > 0.5 ? -0.92 : -0.36;
}

// Focal length of the (shift-lens) camera: verticals stay vertical.
const float FOCAL = 1.5;

// Smooth 1D value noise, 0..1.
float vnoise1(float x) {
    float i = floor(x);
    float f = x - i;
    float u = f * f * (3.0 - 2.0 * f);
    return mix(hash11(i), hash11(i + 1.0), u);
}

// Smoothed audio and phases from the env pass.
struct Env {
    float bass;    // slow bass
    float mids;    // slow mids
    float energy;  // slow overall energy
    float sway;    // phase: folds travel along the curtains (bass speeds it up)
    float shimmer; // phase: fine rays slide sideways (treble speeds it up)
};

Env readEnv() {
    vec4 a = texelFetch(env, ivec2(0, 0), 0);
    vec4 b = texelFetch(env, ivec2(1, 0), 0);
    return Env(a.x, a.y, a.z, b.x, b.y);
}
