// Edge String, pass 2: the line, displaced inwards and outwards by the
// string's shape, shaded as an anti-aliased core with a glow. Its distance
// is divided by the slope's length so steep waves keep their thickness.
// Excited parts glow brighter. Pixels beyond the line's reach return at once.
#include "edge.glsl"

void main() {
    vec2 res = uOutputResolution;
    vec2 px = gl_FragCoord.xy;
    float k = res.y / 1080.0;
    float shortSide = min(res.x, res.y);
    float inset = p_inset * shortSide;
    float swing = p_amplitude * 0.03 * shortSide;
    float glowR = (3.0 + 7.0 * p_glow) * k;
    vec4 e = edgeNearest(px, res);
    if (e.x > inset + 3.0 * swing + 4.0 * glowR) {
        fragColor = vec4(0.0);
        return;
    }
    float perimeter = edgePerimeter(res);
    float h = clamp(texture(wire, vec2(e.y, 0.5)).r, -3.0, 3.0);
    float ds = 3.0 / perimeter;
    float slope = (texture(wire, vec2(e.y + ds, 0.5)).r - texture(wire, vec2(e.y - ds, 0.5)).r)
        * swing / 6.0;
    float d = abs(e.x - inset - h * swing) / sqrt(1.0 + slope * slope);
    float hw = 0.5 * p_thickness * k;
    float core = 1.0 - smoothstep(hw - 0.5, hw + 0.75, d);
    float glow = exp(-d / glowR) * p_glow;

    float excited = clamp(abs(h) * 1.5, 0.0, 1.0);
    float x = clamp(px.x / res.x, 0.0, 1.0);
    float side = mix(uEnergyL, uEnergyR, smoothstep(0.0, 1.0, x));
    float level = (0.3 + 0.9 * excited + 0.25 * side) * mix(1.0, 0.6, uSilence);
    float a = clamp((core + 0.45 * glow) * level, 0.0, 1.0);
    vec3 c = palette(e.y + 0.4 * excited + 0.01 * uTime);
    c /= max(max(c.r, max(c.g, c.b)), 0.2);
    fragColor = vec4(c * a, a);
}
