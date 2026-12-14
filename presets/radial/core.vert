// Radial core: one quad around the centre, big enough for the beat ring.
#include "radial.glsl"

out vec2 vPx;   // px from the centre

void main() {
    vec4 g = ringGeom();
    float reach = g.z + g.w * 1.25 + 24.0;
    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1)) * 2.0 - 1.0;
    vPx = corner * reach;
    gl_Position = vec4((g.xy + vPx) / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
