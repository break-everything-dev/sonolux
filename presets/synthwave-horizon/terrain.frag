// Terrain heights from the spectrum history, one texel per (|x|, age).
// The valley is flat; beside it the spectrum is laid out from treble (near
// the road) to bass (far out), mirrored beyond that so ranges continue to
// the horizon, on top of gentle hills that keep the land alive in silence.
#include "synthwave.glsl"

void main() {
    float ax = vUv.x * XMAX;
    float age = vUv.y;
    float side = smoothstep(ROAD, ROAD + 1.4, ax);
    if (side <= 0.0) {
        fragColor = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    // Frequency: treble at the road, bass at SPAN, then back up (mirror).
    float w = (ax - ROAD) / SPAN;
    float f = 1.0 - abs(fract(w * 0.5) * 2.0 - 1.0);
    f = 1.0 - f;
    f = 0.04 + 0.88 * f;

    // Smooth over a few rows and bins so the land has no stair-steps.
    float s = 0.0;
    float norm = 0.0;
    for (int j = -1; j <= 1; j++) {
        float wa = 1.0 - abs(float(j)) * 0.4;
        float a = age + float(j) * (2.0 / 256.0);
        s += wa * (history(f - 0.01, a) + history(f + 0.01, a));
        norm += 2.0 * wa;
    }
    s /= norm;

    float row = rowAtAge(age);
    // Mountains grow towards the outside.
    float outer = 0.75 + 0.5 * smoothstep(ROAD, ROAD + SPAN, ax);
    float peaks = 2.6 * pow(s, 1.6);
    // Hills pinned to the rows (periods divide 256, so the wrap is seamless);
    // the left (r) and right (g) ranges get different hills.
    vec2 hills = vec2(
        0.55 + 0.25 * sin(ax * 1.3 + 2.0 * sin(row * TAU / 64.0)) + 0.2 * sin(ax * 2.3 - row * TAU / 32.0),
        0.55 + 0.25 * sin(ax * 1.1 + 1.0 + 2.0 * sin(row * TAU / 128.0 + 2.0)) + 0.2 * sin(ax * 2.7 + row * TAU / 64.0));
    vec2 h = side * outer * (0.18 * hills + peaks * (0.7 + 0.3 * hills));
    fragColor = vec4(h, 0.0, 1.0);
}
