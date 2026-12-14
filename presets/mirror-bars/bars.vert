// Mirror bars: one quad per bar. Upper bars grow up from the horizon,
// lower ones grow down; vLocal.y always runs away from the line.
#include "mirror.glsl"

out vec2 vLocal;          // px: x across the bar, y away from the horizon
flat out float vHalfW;    // half bar width, px
flat out float vLen;      // bar length, px
flat out float vGlowR;    // glow radius, px
flat out float vFreq;     // 0..1 position on the frequency axis
flat out float vLevel;    // 0..1
flat out float vMaxLen;   // longest possible bar, px
flat out float vLower;    // 1 for the reflected (right channel) half

void main() {
    int n = mirrorBars();
    bool lower = gl_InstanceID >= n;
    int i = lower ? gl_InstanceID - n : gl_InstanceID;
    if (i >= n) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        vLocal = vec2(0.0);
        vHalfW = vLen = vGlowR = vFreq = vLevel = vMaxLen = vLower = 0.0;
        return;
    }
    vec3 r = mirrorRange(i, n);
    float level = mirrorLevel(r, !lower);

    float W = uResolution.x;
    float slot = W / float(n);
    float halfW = clamp(0.25 * slot, 0.75, 3.5);
    float maxLen = mirrorMaxLen();
    float len = max(level * maxLen, 2.0 * halfW);
    float glowR = (4.0 + 2.0 * halfW) * p_glow;

    vLevel = level;
    vFreq = r.z;
    vHalfW = halfW;
    vLen = len;
    vGlowR = glowR;
    vMaxLen = maxLen;
    vLower = lower ? 1.0 : 0.0;

    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    float margin = glowR + 3.0;
    // Bars start 2 px off the line so the line itself stays crisp.
    vec2 local = vec2(mix(-halfW - margin, halfW + margin, corner.x), mix(-margin, len + margin, corner.y));
    vLocal = local;

    float cx = (float(i) + 0.5) * slot;
    float y0 = horizonY();
    float y = lower ? y0 - 2.0 - local.y : y0 + 2.0 + local.y;
    gl_Position = vec4(vec2(cx + local.x, y) / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
