// Shared by the lava-lamp passes: the lamp's shape and the wax space.

const int MAX_BLOBS = 16;

// Glass interior (where the wax lives), centred units, lamp mode.
const float GLASS_Y0 = -0.47;
const float GLASS_Y1 = 0.6;

// Half-width of the glass interior at height y (lamp mode): a tapered
// "rocket" that is widest just above the base.
float glassW(float y) {
    float t = clamp((y - GLASS_Y0) / (GLASS_Y1 - GLASS_Y0), 0.0, 1.0);
    float w = mix(0.205, 0.105, pow(t, 1.1));
    // Rounded shoulders where the glass meets the base and the cap.
    w *= sqrt(clamp(t / 0.06, 0.0, 1.0)) * 0.25 + 0.75 * step(0.0, t);
    return w;
}

// Wax space limits: inside the glass in lamp mode, the whole surface
// otherwise.
float waxY0() { return p_vessel ? GLASS_Y0 + 0.01 : -1.0; }
float waxY1() { return p_vessel ? GLASS_Y1 - 0.02 : 1.0; }
// (uAspect is the *current target's* aspect, which in the 16x1 simulation
// pass is 16, so use the output's.)
float waxW(float y) {
    float aspect = uOutputResolution.x / max(uOutputResolution.y, 1.0);
    return p_vessel ? glassW(y) - 0.01 : aspect * 0.95;
}

// Constant per-blob radius.
float blobRadius(int i) {
    float s = p_vessel ? 1.0 : 2.6;
    return s * (0.032 + 0.03 * hash11(float(i) * 7.31 + 0.5));
}

// Texel of the wax buffer that holds slow audio envelopes instead of a blob
// (p_blobs never reaches it): x = slow bass, y = slow energy, z = slow mids.
const int ENV_TEXEL = MAX_BLOBS - 1;

// Eased beat swell: 0 on the beat frame, peaks ~90 ms later, gone by 250 ms
// (uBeat = (1 - age / 0.25 s)^2). Pulses without a one-frame jump.
float beatSwell() {
    if (uBeat <= 0.0) {
        return 0.0;
    }
    float a = 1.0 - sqrt(clamp(uBeat, 0.0, 1.0));
    return sin(PI * a) * (1.0 - a) * 1.55;
}
