// Wave line: anti-aliased core with a white-hot centre and a soft glow.
#include "wave.glsl"

in float vAcross;
in float vX;
flat in int vChannel;
flat in float vHalfWidth;
flat in float vGlowR;

void main() {
    float d = abs(vAcross);
    float core = clamp(vHalfWidth - d + 0.5, 0.0, 1.0);
    float hot = smoothstep(vHalfWidth + 0.5, 0.0, d);

    vec3 col = palette(lineHue(vX, vChannel));
    vec3 coreCol = mix(col, vec3(1.0), 0.45 * hot * hot) * (1.0 + 0.25 * uBeat);

    float g = 0.0;
    if (vGlowR > 0.0) {
        float o = max(d - vHalfWidth, 0.0);
        g = glowFalloff(o, vGlowR * 0.3) * smoothstep(vGlowR, 0.0, o);
        g *= (0.35 + 0.25 * uEnergy) * (1.0 + 0.6 * uBeat);
    }
    float rest = mix(1.0, 0.45, uSilence);
    vec3 rgb = (coreCol * core + col * g * (1.0 - core)) * rest;
    float a = (core + g * 0.6 * (1.0 - core)) * rest;
    fragColor = vec4(rgb, a);
}
