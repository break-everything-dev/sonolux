// Dust: a soft round dot with a little glow, brighter after a beat and
// twinkling with the treble. Fades out at silence.
#include "halo.glsl"

in vec2 vLocal;
flat in float vSize;
flat in float vGlow;
flat in float vHue;
flat in float vTwinkle;

void main() {
    float d = length(vLocal);
    float core = clamp(vSize + 0.5 - d, 0.0, 1.0);
    float glow = glowFalloff(d, vSize * 1.2) * smoothstep(vSize * 4.0 + 2.0, 0.0, d) * 0.35;
    float bright = (0.35 + 0.4 * uEnergy + 0.5 * vGlow) * vTwinkle * mix(1.0, 0.15, uSilence);
    vec3 col = mix(palette(vHue), vec3(1.0), 0.35 + 0.3 * min(vGlow, 1.0));
    float k = (core + glow) * bright;
    fragColor = vec4(col * k, min(k, 1.0) * 0.85);
}
