// Shared by the wax-lamp passes: the lamp's shape and the wax space.

const int MAX_BLOBS = 16;

// The glass: a wide jar with a domed top, standing on a low wooden foot.
// Interior (where the wax lives), centred units, lamp mode.
const float GLASS_Y0 = -0.66;
const float GLASS_Y1 = 0.62;
const float GLASS_R = 0.27;                       // half-width, and the dome's radius
const float GLASS_CORNER = 0.07;                  // rounding at the foot
const float DOME_Y = GLASS_Y1 - GLASS_R;          // where the dome starts

// Signed distance to the glass interior, grown outwards by `grow`.
float glassDist(vec2 p, float grow) {
    p.x = abs(p.x);
    if (p.y > DOME_Y) {
        return length(p - vec2(0.0, DOME_Y)) - GLASS_R - grow;
    }
    vec2 d = vec2(p.x - (GLASS_R - GLASS_CORNER), GLASS_Y0 + GLASS_CORNER - p.y);
    return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - GLASS_CORNER - grow;
}

// Half-width of the glass interior at height y (lamp mode).
float glassW(float y) {
    float up = max(y - DOME_Y, 0.0);
    float down = max(GLASS_Y0 + GLASS_CORNER - y, 0.0);
    float dome = sqrt(max(GLASS_R * GLASS_R - up * up, 0.0));
    return dome - GLASS_CORNER + sqrt(max(GLASS_CORNER * GLASS_CORNER - down * down, 0.0));
}

// Wax space limits: inside the glass in lamp mode, the whole surface
// otherwise.
float waxY0() { return p_vessel ? GLASS_Y0 + 0.01 : -1.0; }
float waxY1() { return p_vessel ? GLASS_Y1 - 0.02 : 1.0; }
// (uAspect is the *current target's* aspect, which in the 16x1 simulation
// pass is 16, so use the output's.)
float waxW(float y) {
    float aspect = uOutputResolution.x / max(uOutputResolution.y, 1.0);
    return p_vessel ? max(glassW(y) - 0.01, 0.0) : aspect * 0.95;
}

// Constant per-blob radius.
float blobRadius(int i) {
    float s = p_vessel ? 1.12 : 2.6;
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
