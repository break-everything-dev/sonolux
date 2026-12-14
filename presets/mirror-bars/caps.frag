// Peak caps: one texel per bar in a persistent 192x1 buffer, for the upper
// (left channel) bars.
// r = cap level, g = hold time left (s), b = fall speed (levels/s).
// Caps jump up with their bar, hold briefly, then fall with gravity.
#include "mirror.glsl"

const float HOLD = 0.35;
const float GRAVITY = 1.8;

void main() {
    int i = int(gl_FragCoord.x);
    int n = mirrorBars();
    if (i >= n) {
        fragColor = vec4(0.0);
        return;
    }
    vec4 prev = texelFetch(caps, ivec2(i, 0), 0);
    float level = mirrorLevel(mirrorRange(i, n), true, mirrorMean());
    float cap = prev.r;
    float hold = prev.g;
    float speed = prev.b;
    float dt = min(uDelta, 0.1);
    if (level >= cap) {
        cap = level;
        hold = HOLD;
        speed = 0.0;
    } else if (hold > 0.0) {
        hold -= dt;
    } else {
        speed += GRAVITY * dt;
        cap = max(cap - speed * dt, level);
    }
    fragColor = vec4(cap, hold, speed, 1.0);
}
