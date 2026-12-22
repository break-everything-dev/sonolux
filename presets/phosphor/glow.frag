// Phosphor glow: the persistence screen as light. Intensity is tone-mapped
// once, here: faint traces take the palette's deep teal, dense ones climb
// to its pale end (further as a riser builds and in the drop). Each trace
// keeps the colour the music burnt it in: a note's hue, the snare's amber.
#include "phosphor.glsl"

void main() {
    vec4 s = texture(screen, vUv);
    float e = s.r;
    float tint = e > 1e-5 ? s.g / e : 0.0;
    float hot = e > 1e-5 ? clamp(s.b / e, 0.0, 1.0) : 0.0;
    float wind = riserWind();
    float open = dropOpen();
    float m = 1.0 - exp(-e * 0.9);
    vec3 col = palette(clamp(0.42 + 0.5 * m + 0.05 * uMid + 0.12 * wind + 0.06 * open, 0.0, 1.0));
    if (abs(tint) > 1e-3) {
        col = hueTurn(col, clamp(tint, -0.3, 0.3));
    }
    if (hot > 1e-3) {
        col = mix(col, snareColour(col), hot);
    }
    vec3 rgb = col * m * 0.9;
    // Alpha follows the light itself: faint teal glow tints the wallpaper
    // instead of covering it.
    float a = min(max(rgb.r, max(rgb.g, rgb.b)), 1.0);

    if (uTransparent < 0.5) {
        // Window / full-screen: dark glass with a faint graticule, which a
        // riser lights up step by step.
        vec2 p = gl_FragCoord.xy - 0.5 * uResolution;
        float R = scopeRadius();
        float r = length(p);
        vec3 glass = palette(0.08) * 0.35 * (1.0 - smoothstep(0.0, R * 1.6, r)) * (1.0 + 1.5 * wind) + palette(0.0) * 0.5;
        float ring = clamp(1.0 - abs(r - R * 0.72), 0.0, 1.0) * 0.08;
        float cross = (clamp(1.0 - abs(p.x), 0.0, 1.0) + clamp(1.0 - abs(p.y), 0.0, 1.0)) * 0.05 * step(r, R * 0.72);
        vec3 grat = palette(0.5) * (ring + cross) * (1.0 + 5.0 * wind);
        rgb += (glass + grat) * (1.0 - min(a, 1.0));
        a = 1.0;
    }
    fragColor = vec4(rgb, a);
}
