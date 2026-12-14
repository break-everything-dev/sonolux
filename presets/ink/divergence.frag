// Ink, divergence: r = last frame's pressure (a warm start for the
// solver), g = divergence of the new velocity.
#include "ink.glsl"

vec2 velAt(ivec2 c) {
    ivec2 s = ivec2(textureSize(vel, 0));
    return texelFetch(vel, clamp(c, ivec2(0), s - 1), 0).rg;
}

void main() {
    ivec2 c = ivec2(gl_FragCoord.xy);
    vec2 h = cellSize();
    float div = (velAt(c + ivec2(1, 0)).x - velAt(c - ivec2(1, 0)).x) / (2.0 * h.x)
        + (velAt(c + ivec2(0, 1)).y - velAt(c - ivec2(0, 1)).y) / (2.0 * h.y);
    float p = uFrame < 0.5 ? 0.0 : texelFetch(pres, c, 0).r * 0.9;
    fragColor = vec4(p, div, 0.0, 1.0);
}
