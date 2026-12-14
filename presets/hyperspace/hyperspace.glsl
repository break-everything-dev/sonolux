// Hyperspace: shared flight model and projection.
//
// Stars sit in a cylinder around the flight axis, spread over HS_DEPTH units
// ahead of the camera. The ship's position along the axis comes from the
// flight buffer (integrated speed, wrapped to HS_DEPTH so precision never
// degrades). A star's streak runs from where it is now to where it was a
// "shutter" ago, so streaks lengthen with speed and with the warp envelope.

const float HS_DEPTH = 24.0;
const float HS_NEAR = 0.25;

vec4 hsFlight() {
    return texelFetch(flight, ivec2(0, 0), 0);
}

// Vanishing point (screen units), gently steering.
vec2 hsCentre() {
    float t = uMusicTime * 0.05;
    return vec2(0.12 * sin(t * 1.3 + uSeed * 6.0), 0.07 * sin(t * 0.9 + 1.0)) * (1.0 - 0.5 * uSilence);
}

float hsFocal() {
    return 0.9;
}

// Star position on screen (units: y -1..1) for lateral position q and depth z.
vec2 hsProject(vec2 q, float z) {
    return hsCentre() + q * hsFocal() / max(z, 1e-3);
}
