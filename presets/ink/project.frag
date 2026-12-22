// Ink, projection: subtract the pressure gradient so the flow is
// (nearly) divergence free, which is what makes it swirl like water.
#include "ink.glsl"

float pAt(ivec2 c) {
    ivec2 s = ivec2(textureSize(pres, 0));
    return texelFetch(pres, clamp(c, ivec2(0), s - 1), 0).r;
}

void main() {
    ivec2 c = ivec2(gl_FragCoord.xy);
    ivec2 size = ivec2(uResolution);
    vec2 h = cellSize();
    vec2 g = vec2(pAt(c + ivec2(1, 0)) - pAt(c - ivec2(1, 0)), pAt(c + ivec2(0, 1)) - pAt(c - ivec2(0, 1))) / (2.0 * h);
    vec2 v = texelFetch(vel, c, 0).rg - g;
    if (c.x == 0 || c.x == size.x - 1) {
        v.x = 0.0;
    }
    if (c.y == 0 || c.y == size.y - 1) {
        v.y = 0.0;
    }
    fragColor = vec4(clamp(v, vec2(-3.0), vec2(3.0)), 0.0, 1.0);
}
