// Backdrop: night sky that warms towards the horizon and a darker sea
// below it, both from the palette's deep end.
#include "mirror.glsl"

in vec2 vPx;

void main() {
    float y = (vPx.y - horizonY()) / (0.5 * uResolution.y);
    float x = vPx.x / uResolution.x - 0.5;
    float up = clamp(y, 0.0, 1.0);
    float down = clamp(-y, 0.0, 1.0);
    vec3 deep = palette(0.02);
    vec3 dusk = palette(0.22);
    vec3 sky = mix(dusk * 0.55, deep * 0.6, smoothstep(0.0, 0.9, up));
    vec3 sea = mix(dusk * 0.3, deep * 0.35, smoothstep(0.0, 0.6, down));
    vec3 col = y >= 0.0 ? sky : sea;
    // A faint glow sits on the horizon, centred, breathing with the bass.
    float glow = exp(-abs(y) * 7.0) * exp(-x * x * 3.0) * (0.10 + 0.10 * uBass) * mix(1.0, 0.5, uSilence);
    col += palette(0.5) * glow;
    fragColor = vec4(col, 1.0);
}
