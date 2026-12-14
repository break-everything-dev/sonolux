// Wave fill: a strip from the curve down to the bottom edge.
#include "wave.glsl"

out float vT;   // 1 at the curve, 0 at the bottom
out float vX;
flat out int vChannel;

void main() {
    int channel = gl_InstanceID;
    vChannel = channel;
    if (channel == 1 && !p_stereo) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        vT = 0.0;
        vX = 0.0;
        return;
    }
    int points = max(uVertexCount / 2, 2);
    int k = gl_VertexID / 2;
    float x = float(k) / float(points - 1);
    int i = clamp(int(x * float(CURVE_POINTS - 1) + 0.5), 0, CURVE_POINTS - 1);
    vec2 v = texelFetch(curve, ivec2(i, 0), 0).rg;
    float shapeY = clamp(channel == 0 ? v.x : v.y, -2.4, 2.4);
    bool onCurve = gl_VertexID % 2 == 0;
    float y = onCurve ? max(p_position * uResolution.y + shapeY * curveAmp(), 0.0) : 0.0;
    vT = onCurve ? 1.0 : 0.0;
    vX = x;
    gl_Position = vec4(vec2(x * uResolution.x, y) / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
