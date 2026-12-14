// Circle line: anti-aliased core with a pale-hot centre and a soft glow.
// Where the two channels overlap (centred sounds) their colours add up to
// a lighter tone; stereo width splits them into pink and cyan.
#include "circle.glsl"

in float vAcross;
in float vX;
flat in int vChannel;
flat in float vHalfWidth;
flat in float vGlowR;
flat in float vStrength;

void main() {
    float d = abs(vAcross);
    float core = clamp(vHalfWidth - d + 0.5, 0.0, 1.0);
    float hot = smoothstep(vHalfWidth + 0.5, 0.0, d);
    vec3 col = palette(ringHue(vX, vChannel));
    vec3 coreCol = mix(col, vec3(1.0), 0.35 * hot * hot) * (1.0 + 0.2 * uBeat);

    float o = max(d - vHalfWidth, 0.0);
    float g = glowFalloff(o, vGlowR * 0.3) * smoothstep(vGlowR, 0.0, o);
    g *= (0.2 + 0.55 * uEnergy) * (1.0 + 0.4 * uBeat);

    // Two lines add up, so each one is a little under full strength.
    float k = (p_stereo ? 0.72 : 1.0) * mix(1.0, 0.45, uSilence) * vStrength;
    vec3 rgb = (coreCol * core + col * g * (1.0 - core)) * k;
    float a = (core + g * 0.6 * (1.0 - core)) * k;
    fragColor = vec4(rgb, a);
}
