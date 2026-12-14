// Circle line: a closed ribbon around the ring, pushed to either side of
// the curve far enough to leave room for the glow. Instance 0 = left (or
// the mix), 1 = right (stereo only).
#include "circle.glsl"

out float vAcross;          // signed distance from the centre line, px
out float vX;               // 0..1 around the ring
flat out int vChannel;
flat out float vHalfWidth;  // px
flat out float vGlowR;      // px

void main() {
    int channel = gl_InstanceID;
    vChannel = channel;
    if (channel == 1 && !p_stereo) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        vAcross = vX = vHalfWidth = vGlowR = 0.0;
        return;
    }
    // uVertexCount = 2 * (RING_POINTS + 1): the last pair repeats the first.
    int k = gl_VertexID / 2;
    float side = (gl_VertexID % 2 == 0) ? -1.0 : 1.0;
    float x = float(k) / float(RING_POINTS);

    vec4 g = ringGeom();
    vec2 p = ringPoint(k, channel, g);
    vec2 t = ringPoint(k + 1, channel, g) - ringPoint(k - 1, channel, g);
    t = length(t) > 1e-4 ? normalize(t) : vec2(1.0, 0.0);
    vec2 n = vec2(-t.y, t.x);

    float s = pxScale();
    float hw = max(0.5 * p_thickness * (1.0 + 0.3 * uBass) * s, 0.6);
    float glowR = (5.0 + 2.0 * p_thickness) * s;
    float reach = hw + glowR + 1.5;
    vAcross = side * reach;
    vX = x;
    vHalfWidth = hw;
    vGlowR = glowR;
    gl_Position = vec4((p + n * side * reach) / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
