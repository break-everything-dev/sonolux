// Ring: one quad around the centre, big enough for the longest spike and
// its glow.
#include "halo.glsl"

out vec2 vPx;   // px from the (shaken) centre

void main() {
    float reach = haloRadius() * 1.05 + haloSpikeLen() * 1.15 + 24.0;
    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1)) * 2.0 - 1.0;
    vPx = corner * reach;
    gl_Position = vec4((haloCentre() + vPx) / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
