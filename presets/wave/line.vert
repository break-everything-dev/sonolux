// Wave line: a ribbon around the smoothed waveform. Each pair of vertices is
// one point on the curve, pushed to either side along the curve's normal far
// enough to leave room for the glow.
#include "wave.glsl"

out float vAcross;        // signed distance from the centre line, px
out float vX;             // 0..1 along the line
flat out int vChannel;
flat out float vHalfWidth; // half line thickness, px
flat out float vGlowR;     // glow radius, px

void main() {
    int channel = gl_InstanceID;
    vChannel = channel;
    if (channel == 1 && !p_stereo) {
        // Mono: the second instance is not drawn (degenerate, clipped).
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        vAcross = 0.0;
        vX = 0.0;
        vHalfWidth = 0.0;
        vGlowR = 0.0;
        return;
    }
    int points = max(uVertexCount / 2, 2);
    int k = gl_VertexID / 2;
    float side = (gl_VertexID % 2 == 0) ? -1.0 : 1.0;
    float stepX = 1.0 / float(points - 1);
    float x = float(k) * stepX;
    float W = uResolution.x;

    vec2 p = vec2(x * W, curveY(x, channel));
    vec2 pa = vec2((x - stepX) * W, curveY(x - stepX, channel));
    vec2 pb = vec2((x + stepX) * W, curveY(x + stepX, channel));
    vec2 t = pb - pa;
    t = length(t) > 1e-4 ? normalize(t) : vec2(1.0, 0.0);
    vec2 n = vec2(-t.y, t.x);

    float hw = 0.5 * p_thickness * (1.0 + 0.35 * uBass);
    float glowR = p_glow * (6.0 + 2.5 * p_thickness);
    float reach = hw + glowR + 1.5;
    vec2 pos = p + n * side * reach;

    vAcross = side * reach;
    vX = x;
    vHalfWidth = hw;
    vGlowR = glowR;
    gl_Position = vec4(pos / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
