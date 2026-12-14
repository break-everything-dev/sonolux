// Radial bars: rounded bar with a light-from-within gradient, a small peak
// dot and soft glow. Premultiplied output, blended additively.
#include "radial.glsl"

in vec2 vLocal;
flat in float vHalfW;
flat in float vLen;
flat in float vPeak;
flat in float vGlowR;
flat in float vFreq;
flat in float vLevel;
flat in float vMaxLen;
flat in float vInner;

void main() {
    float alive = 1.0 - uSilence;
    vec2 p = vLocal - vec2(0.0, vLen * 0.5);
    float d = sdRoundBox(p, vec2(vHalfW, vLen * 0.5), vHalfW);
    float body = clamp(0.5 - d, 0.0, 1.0);

    // Colour by frequency around the ring; tips run a little hotter.
    float h = clamp(vLocal.y / vMaxLen, 0.0, 1.0);
    vec3 col = palette(0.04 + 0.86 * vFreq);
    float tip = smoothstep(vLen - 4.0 * vHalfW, vLen, vLocal.y) * smoothstep(0.1, 0.5, vLevel);
    col = mix(col, mix(col, vec3(1.0), 0.45), tip * 0.6);
    // Bars start faint at the ring and gain light outwards.
    float fade = mix(0.55, 1.0, smoothstep(0.0, max(vLen, 1.0), vLocal.y));
    float presence = mix(0.4, 1.0, smoothstep(0.0, 0.15, vLevel)) * mix(1.0, 0.3, uSilence);
    float a = body * fade * presence;

    float dot = 0.0;
    if (vPeak > 0.0) {
        float dp = length(vLocal - vec2(0.0, vPeak)) - vHalfW * 0.85;
        dot = clamp(0.5 - dp, 0.0, 1.0) * 0.85 * alive;
    }
    vec3 dotCol = mix(col, vec3(1.0), 0.5);

    float g = 0.0;
    if (vGlowR > 0.0) {
        float r = vGlowR * (0.45 + 0.55 * vLevel);
        float o = max(d, 0.0);
        g = glowFalloff(o, r * 0.3) * smoothstep(r, 0.0, o);
        g *= (0.05 + 0.25 * vLevel) * (1.0 + 0.5 * uBeat) * mix(0.4, 1.0, h + 0.3) * alive;
    }

    vec3 rgb = col * a + dotCol * dot + col * g;
    float alpha = max(a, dot) + g * 0.6;
    // Reflections are faint and fade out towards the centre.
    float k = vInner > 0.5 ? 0.3 * (1.0 - smoothstep(0.0, vMaxLen, vLocal.y)) : 1.0;
    fragColor = vec4(rgb, alpha) * k;
}
