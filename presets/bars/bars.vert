// Bars: one instance per bar, drawn as a quad that covers the bar, its peak
// cap and room for the glow. All per-bar audio work happens here, once per
// vertex, so the fragment shader stays cheap at any resolution.
#include "bars.glsl"

out vec2 vLocal;      // pixels from the bar's base centre (x right, y along the bar)
flat out float vHalfW;  // half bar width, px
flat out float vLen;    // bar length, px (at least a dot)
flat out float vRadius; // corner radius, px
flat out float vPeak;   // peak cap centre, px from the base (< 0 = hidden)
flat out float vCapH;   // peak cap height, px
flat out float vGlowR;  // glow radius, px
flat out float vFreq;   // 0..1 position on the frequency axis
flat out float vLevel;  // 0..1 bar level
flat out float vMaxLen; // tallest possible bar, px

void main() {
    int n = max(uInstanceCount, 1);
    int i = gl_InstanceID;
    float W = uResolution.x;
    float H = uResolution.y;

    vFreq = barRange(i, n).z;
    float level = barLevel(i, n);
    float pk = texelFetch(caps, ivec2(min(i, 255), 0), 0).r;
    vLevel = level;

    // Geometry in pixels.
    float slot = W / float(n);
    float halfW = max(0.5 * slot * (1.0 - p_gap), 0.75);
    float base = max(2.0, min(halfW, H * 0.03));
    float maxLen = max(H * p_height - base - 2.0, 4.0);
    float radius = p_rounded ? halfW : min(halfW * 0.25, 2.0);
    float len = max(level * maxLen, 2.0 * radius);
    float capH = clamp(halfW * 0.55, 1.5, 6.0);
    float gapAbove = capH + 1.5;
    float peakPos = max(pk * maxLen, len) + gapAbove;
    bool showPeak = p_peaks && pk > 0.03 && peakPos + capH < H - base + 1.0;
    float glowR = (3.0 + 2.2 * halfW) * p_glow;

    vHalfW = halfW;
    vLen = len;
    vRadius = radius;
    vPeak = showPeak ? peakPos : -1.0;
    vCapH = capH;
    vGlowR = glowR;
    vMaxLen = maxLen;

    // Quad corners: (0,0) (1,0) (0,1) (1,1) as a triangle strip.
    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    float margin = glowR + 1.5;
    float top = (showPeak ? peakPos + capH * 0.5 : len) + margin;
    vec2 local = vec2(mix(-halfW - margin, halfW + margin, corner.x), mix(-margin, top, corner.y));
    vLocal = local;

    float cx = (float(i) + 0.5) * slot;
    float y = base + local.y;
    if (p_flip) {
        y = H - y;
    }
    vec2 px = vec2(cx + local.x, y);
    gl_Position = vec4(px / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
