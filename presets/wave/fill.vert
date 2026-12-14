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
    float x = float(gl_VertexID / 2) / float(points - 1);
    bool onCurve = gl_VertexID % 2 == 0;
    float y = onCurve ? max(curveY(x, channel), 0.0) : 0.0;
    vT = onCurve ? 1.0 : 0.0;
    vX = x;
    gl_Position = vec4(vec2(x * uResolution.x, y) / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
