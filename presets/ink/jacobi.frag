// Ink, one Jacobi iteration of the pressure Poisson equation
// lap(p) = div(v), with closed walls (the pressure gradient across an edge
// is zero). Run 12 times per frame (`repeat = 12`), warm-started from last frame.
#include "ink.glsl"

float pAt(ivec2 c) {
    ivec2 s = ivec2(uResolution);
    return texelFetch(pres, clamp(c, ivec2(0), s - 1), 0).r;
}

void main() {
    ivec2 c = ivec2(gl_FragCoord.xy);
    vec2 h = cellSize();
    vec2 ih2 = 1.0 / (h * h);
    float div = texelFetch(pres, c, 0).g;
    float p = ((pAt(c - ivec2(1, 0)) + pAt(c + ivec2(1, 0))) * ih2.x
        + (pAt(c - ivec2(0, 1)) + pAt(c + ivec2(0, 1))) * ih2.y - div) / (2.0 * (ih2.x + ih2.y));
    fragColor = vec4(clamp(p, -50.0, 50.0), div, 0.0, 1.0);
}
