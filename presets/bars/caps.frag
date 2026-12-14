// Peak caps: one texel per bar in a persistent 256x1 buffer.
// r = cap level, g = hold time left (s), b = fall speed (levels/s).
// Caps jump up with their bar, hold briefly, then fall with gravity.
#include "bars.glsl"

const float HOLD = 0.35;
const float GRAVITY = 1.8;

void main() {
    int i = int(gl_FragCoord.x);
    int n = barCount();
    if (i >= n) {
        fragColor = vec4(0.0);
        return;
    }
    vec4 prev = texelFetch(caps, ivec2(i, 0), 0);
    float level = barLevel(i, n);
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
