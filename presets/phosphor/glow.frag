// Phosphor glow: the persistence screen as light. Intensity is tone-mapped
// once, here: faint traces take the palette's deep teal, dense ones climb
// to its pale end.
#include "phosphor.glsl"

void main() {
    float e = texture(screen, vUv).r;
    float m = 1.0 - exp(-e * 0.9);
    vec3 col = palette(0.42 + 0.5 * m + 0.05 * uMid);
    vec3 rgb = col * m * 0.9;
    // Alpha follows the light itself: faint teal glow tints the wallpaper
    // instead of covering it.
    float a = max(rgb.r, max(rgb.g, rgb.b));

    if (uTransparent < 0.5) {
        // Window / full-screen: dark glass with a faint graticule.
        vec2 p = gl_FragCoord.xy - 0.5 * uResolution;
        float R = scopeRadius();
        float r = length(p);
        vec3 glass = palette(0.08) * 0.35 * (1.0 - smoothstep(0.0, R * 1.6, r)) + palette(0.0) * 0.5;
        float ring = clamp(1.0 - abs(r - R * 0.72), 0.0, 1.0) * 0.08;
        float cross = (clamp(1.0 - abs(p.x), 0.0, 1.0) + clamp(1.0 - abs(p.y), 0.0, 1.0)) * 0.05 * step(r, R * 0.72);
        rgb += (glass + palette(0.5) * (ring + cross)) * (1.0 - a);
        a = 1.0;
    }
    fragColor = vec4(rgb, a);
}
