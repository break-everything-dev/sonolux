// Beam: one quad per segment between consecutive waveform samples, wide
// enough for the beam's halo. Shared by the persistence and live passes.
#include "phosphor.glsl"

out vec2 vLocal;        // px: x along the segment from its start, y across
flat out float vLen;    // segment length, px
flat out float vRadius; // halo radius, px
flat out float vT;      // 0..1 position of the segment in the trace

void main() {
    int i = gl_InstanceID;
    vec2 a = beamPoint(i);
    vec2 b = beamPoint(i + 1);
    vec2 d = b - a;
    float len = length(d);
    vec2 t = len > 1e-4 ? d / len : vec2(1.0, 0.0);
    vec2 n = vec2(-t.y, t.x);
    float s = pxScale();
    float radius = max(5.0 * s * smallScale(), 1.5);

    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    vec2 local = vec2(mix(-radius, len + radius, corner.x), mix(-radius, radius, corner.y));
    vLocal = local;
    vLen = len;
    vRadius = radius;
    vT = float(i) / 1022.0;
    vec2 p = a + t * local.x + n * local.y;
    gl_Position = vec4(p / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
