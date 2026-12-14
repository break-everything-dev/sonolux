// Tower levels with a quick rise and a slow fall.
#include "skyline.glsl"

void main() {
    int i = int(gl_FragCoord.x);
    int n = towerCount();
    if (i >= n) {
        fragColor = vec4(0.0);
        return;
    }
    float prev = texelFetch(levels, ivec2(i, 0), 0).r;
    vec2 b = towerBand(i, n);
    float target = clamp(pow(band(b.x, b.y) * 1.15, 0.9), 0.0, 1.0) * (1.0 - uSilence);
    float dt = clamp(uDelta, 0.0, 0.1);
    float tau = target > prev ? 0.08 : 0.7;
    float level = mix(prev, target, 1.0 - exp(-dt / tau));
    fragColor = vec4(level, 0.0, 0.0, 1.0);
}
