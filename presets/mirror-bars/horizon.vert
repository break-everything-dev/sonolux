// Horizon: one full-width quad around the centre line.
#include "mirror.glsl"

out vec2 vPx;  // px: x across the surface, y from the line

void main() {
    float reach = 18.0 + 30.0 * p_glow;
    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    vPx = vec2(corner.x * uResolution.x, mix(-reach, reach, corner.y));
    vec2 px = vec2(vPx.x, horizonY() + vPx.y);
    gl_Position = vec4(px / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
