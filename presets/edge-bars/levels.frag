// Edge Bars, pass 1: one level per bar. Bars sit evenly round the frame;
// each shows the frequency and speaker of its place on it (edge.glsl). They
// jump up with the music and fall back with gravity.
#include "edge.glsl"

void main() {
    int i = int(gl_FragCoord.x);
    int n = clamp(p_bars, 24, 256);
    if (i >= n) {
        fragColor = vec4(0.0);
        return;
    }
    vec2 res = uOutputResolution;
    vec2 q = edgePoint((float(i) + 0.5) / float(n), res) / res;
    // Lifted like Edge Glow's: most music has far less treble than bass.
    float v = frameLevel(q, p_stereo) * p_sensitivity;
    float level = clamp(pow(clamp(v / 0.8, 0.0, 4.0), 0.75), 0.0, 1.0) * (1.0 - uSilence);
    vec4 prev = texelFetch(levels, ivec2(i, 0), 0);
    float dt = min(uDelta, 0.1);
    float r = prev.r;
    float speed = prev.g;
    if (level >= r) {
        r = level;
        speed = 0.0;
    } else {
        speed += 2.2 * dt;
        r = max(r - speed * dt, level);
    }
    fragColor = vec4(r, speed, 0.0, 1.0);
}
