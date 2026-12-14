// Hyperspace backdrop (window / full-screen only): deep space with a soft
// glow at the vanishing point that swells with the bass and the warp.
#include "hyperspace.glsl"

void main() {
    vec2 s = centered();
    vec4 st = hsFlight();
    vec2 d = s - hsCentre();
    float r = length(d);
    float warp = st.b;
    float glow = glowFalloff(r, 0.08 + 0.05 * uBass + 0.1 * warp) * (0.12 + 0.2 * uBass + 0.35 * warp);
    glow *= 1.0 - 0.6 * uSilence;
    if (uTransparent > 0.5 || !p_backdrop) {
        // Overlay: only a faint vanishing-point glow, alpha follows light.
        vec3 c = palette(0.75) * glow * 0.6;
        float a = clamp(max(c.r, max(c.g, c.b)), 0.0, 1.0);
        fragColor = vec4(c, a);
        return;
    }
    vec3 col = mix(palette(0.02), palette(0.12), exp(-r * 1.2) * 0.6);
    // Faint radial "tunnel" haze that only shows at warp.
    float ang = atan(d.y, d.x);
    float rays = noise(vec2(ang * 6.0, 0.0) + vec2(0.0, st.r * 0.3)) * 0.5 + 0.5;
    col += palette(0.5) * 0.06 * warp * rays * smoothstep(0.1, 0.8, r) * exp(-r * 0.8);
    col += palette(0.8) * glow;
    fragColor = vec4(col, 1.0);
}
