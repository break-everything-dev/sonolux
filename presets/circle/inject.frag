// Echo injection: a faint copy of the lines added into the echo trail,
// stronger with loud music and on beats, so quiet passages leave no wake.
#include "circle.glsl"

in float vAcross;
in float vX;
flat in int vChannel;
flat in float vHalfWidth;
flat in float vGlowR;
flat in float vStrength;

void main() {
    float d = abs(vAcross);
    float core = clamp(vHalfWidth + 0.5 - d, 0.0, 1.0);
    float g = glowFalloff(max(d - vHalfWidth, 0.0), vGlowR * 0.25) * smoothstep(vGlowR, 0.0, d);
    float line = max(core, 0.5 * g);
    // Per-second amount, scaled by the frame time so any frame rate looks the same.
    float amount = p_echoes * (0.25 + 1.1 * uEnergy + 0.8 * uBeat) * (1.0 - uSilence);
    float k = line * amount * vStrength * clamp(uDelta, 0.0, 0.1) * 3.0;
    vec3 col = palette(ringHue(vX, vChannel));
    fragColor = vec4(col * k, k);
}
