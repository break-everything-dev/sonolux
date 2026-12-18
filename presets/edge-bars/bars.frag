// Edge Bars, pass 2: rounded bars standing on the screen's edges, pointing
// inwards. Each pixel looks only at the bar of its slot on the nearest edge.
// Bars too close to a corner are left out, so the two edges' bars never
// cross there. Pixels beyond the longest bar and its glow return at once.
#include "edge.glsl"

void main() {
    vec2 res = uOutputResolution;
    vec2 px = gl_FragCoord.xy;
    float k = res.y / 1080.0;
    float maxLen = p_length * min(res.x, res.y);
    float base = 3.0 * k;
    float glowR = (2.0 + 6.0 * p_glow) * k;
    vec4 e = edgeNearest(px, res);
    if (e.x > base + maxLen + glowR * 3.0) {
        fragColor = vec4(0.0);
        return;
    }
    int n = clamp(p_bars, 24, 256);
    float slot = edgePerimeter(res) / float(n);
    float pos = e.y * float(n);
    int i = int(floor(pos));
    // Keep clear of the corners: the other edge's bars stand there.
    float edgeLen = mod(e.z, 2.0) < 0.5 ? res.x : res.y;
    float along = (floor(pos) + 0.5) * slot - (e.y * edgePerimeter(res) - e.w);
    if (along < maxLen * 0.6 + slot * 0.5 || along > edgeLen - maxLen * 0.6 - slot * 0.5) {
        fragColor = vec4(0.0);
        return;
    }

    float level = texelFetch(levels, ivec2(i, 0), 0).r;
    float hw = max(0.5 * slot * (1.0 - p_gap), 0.75);
    float len = max(level * maxLen, 2.0 * hw);
    // The bar as a pill in its slot: x across it, y out from the edge.
    vec2 local = vec2((fract(pos) - 0.5) * slot, e.x - base - 0.5 * len);
    float sd = sdRoundBox(local, vec2(hw, 0.5 * len), hw);
    float fill = 1.0 - smoothstep(-0.75, 0.75, sd);
    float glow = exp(-max(sd, 0.0) / glowR) * p_glow * 0.6 * level;
    float a = clamp(fill * (0.35 + 0.65 * level) + glow, 0.0, 1.0);

    // Colour runs round the frame; tips are lit.
    float tip = clamp((e.x - base) / max(len, 1.0), 0.0, 1.0);
    vec3 c = palette(e.y + 0.01 * uTime);
    c /= max(max(c.r, max(c.g, c.b)), 0.2);
    c *= 0.7 + 0.5 * tip;
    fragColor = vec4(c * a, a);
}
