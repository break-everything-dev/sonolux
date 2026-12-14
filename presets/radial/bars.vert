// Radial bars: one instance per bar, a quad pointing outwards from the
// ring. Per-bar audio work happens here so the fragment shader stays cheap.
#include "radial.glsl"

out vec2 vLocal;          // px: x across the bar, y outwards from the bar's base
flat out float vHalfW;    // half bar width, px
flat out float vLen;      // bar length, px
flat out float vPeak;     // peak dot centre, px from the base (< 0 = hidden)
flat out float vGlowR;    // glow radius, px
flat out float vFreq;     // 0..1 position on the frequency axis
flat out float vLevel;    // 0..1 bar level
flat out float vMaxLen;   // longest possible bar, px
flat out float vInner;    // 1 for the faint inward reflection, else 0

void main() {
    // Instances 0..n-1 are the bars, n..2n-1 their short inward reflections.
    int n = ringBars();
    bool inner = gl_InstanceID >= n;
    int i = inner ? gl_InstanceID - n : gl_InstanceID;
    if (i >= n) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        vLocal = vec2(0.0);
        vHalfW = vLen = vPeak = vGlowR = vFreq = vLevel = vMaxLen = vInner = 0.0;
        return;
    }
    vec4 g = ringGeom();
    vec3 r = radialRange(i, n);
    bool left = radialIsLeft(i, n);
    float level = radialShape(radialBand(r.x, r.y, left), r.z);
    // Peak hold is mono; scale it by this side's share so a hard-panned
    // sound leaves no orphan dots on the silent side.
    float mono = max(band(r.x, r.y), 1e-3);
    float pk = radialShape(peak(r.z) * min(radialBand(r.x, r.y, left) / mono, 1.0), r.z);

    float gap = max(3.0, g.z * 0.05);
    float slot = TAU * (g.z + gap) / float(n);
    float halfW = clamp(slot * 0.31, 0.9, 7.0);
    float maxLen = inner ? g.z * 0.3 : g.w;
    float len = max(level * maxLen, 2.0 * halfW);
    float glowR = (4.0 + 2.5 * halfW) * p_glow * (inner ? 0.5 : 1.0);
    bool showPeak = !inner && pk > level + 0.04 && pk > 0.06;
    float peakPos = max(pk * maxLen, len) + 2.5 * halfW;

    vLevel = level;
    vFreq = r.z;
    vHalfW = halfW;
    vLen = len;
    vPeak = showPeak ? peakPos : -1.0;
    vGlowR = glowR;
    vMaxLen = maxLen;
    vInner = inner ? 1.0 : 0.0;

    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    float margin = glowR + 1.5;
    float top = (showPeak ? peakPos + halfW : len) + margin;
    vec2 local = vec2(mix(-halfW - margin, halfW + margin, corner.x), mix(-margin, top, corner.y));
    vLocal = local;

    float a = ringSpin() + (float(i) + 0.5) / float(n) * TAU;
    vec2 dir = vec2(sin(a), cos(a));
    vec2 side = vec2(dir.y, -dir.x);
    // Reflections start just inside the rim and point at the centre.
    vec2 px = inner ? g.xy + dir * (g.z - gap - local.y) - side * local.x
                    : g.xy + dir * (g.z + gap + local.y) + side * local.x;
    gl_Position = vec4(px / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
