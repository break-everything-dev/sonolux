// Mirror bars: light that climbs from the horizon (cool) to the tips
// (warm). The lower half is the right channel drawn as a reflection on
// water: dimmer, fading faster, gently rippling.
#include "mirror.glsl"

in vec2 vLocal;
flat in float vHalfW;
flat in float vLen;
flat in float vGlowR;
flat in float vFreq;
flat in float vLevel;
flat in float vMaxLen;
flat in float vLower;
flat in float vCap;

void main() {
    float alive = 1.0 - uSilence;
    vec2 q = vLocal;
    float h = clamp(q.y / vMaxLen, 0.0, 1.0);
    float refl = vLower;

    // Water: sideways ripple that grows away from the horizon.
    float wob = sin(q.y * 0.16 - uMusicTime * 2.6 + vFreq * 7.0) + 0.4 * sin(q.y * 0.41 + uTime * 1.3);
    q.x += refl * p_ripple * wob * min(q.y * 0.03, 1.6);

    vec2 p = q - vec2(0.0, vLen * 0.5);
    float d = sdRoundBox(p, vec2(vHalfW, vLen * 0.5), vHalfW);
    float body = clamp(0.5 - d, 0.0, 1.0);

    // Colour climbs the palette with height: cool near the line, hot at the top.
    float t = 0.5 + 0.45 * h + 0.08 * vFreq;
    vec3 col = palette(clamp(t, 0.0, 1.0));
    float tip = smoothstep(vLen - 3.0 * vHalfW, vLen, q.y) * smoothstep(0.08, 0.4, vLevel);
    col = mix(col, vec3(1.0), 0.4 * tip * (1.0 - refl));

    float presence = mix(0.45, 1.0, smoothstep(0.0, 0.12, vLevel)) * mix(1.0, 0.3, uSilence);
    float a = body * presence;

    // Reflection: dimmer, fading with distance, with faint horizontal
    // streaks like light broken up on the water surface.
    if (refl > 0.5) {
        float streak = 0.78 + 0.22 * sin(q.y * 1.3 + uTime * 1.3 + sin(q.y * 0.17) * 2.0);
        a *= 0.62 * mix(1.0, 0.25, smoothstep(0.0, vMaxLen * 0.9, q.y)) * mix(1.0, streak, p_ripple / 1.5);
    }

    float g = 0.0;
    if (vGlowR > 0.0) {
        float r = vGlowR * (0.45 + 0.55 * vLevel);
        float o = max(d, 0.0);
        g = glowFalloff(o, r * 0.3) * smoothstep(r, 0.0, o);
        g *= (0.05 + 0.22 * vLevel) * (1.0 + 0.5 * uBeat) * alive * (1.0 - 0.5 * refl);
    }

    // Peak cap: a small pale dash that holds the recent peak.
    float cap = 0.0;
    if (vCap > 0.0) {
        float cd = sdRoundBox(q - vec2(0.0, vCap), vec2(vHalfW, 0.6 * vHalfW + 0.4), 0.5 * vHalfW);
        cap = clamp(0.5 - cd, 0.0, 1.0) * 0.85 * mix(1.0, 0.3, uSilence);
    }
    vec3 capCol = mix(palette(0.92), vec3(1.0), 0.5);

    vec3 rgb = col * a + col * g + capCol * cap;
    float alpha = a + g * 0.6 + cap;
    // A faint dark outline (desktop only) keeps the bars legible over light
    // wallpapers; on dark ones it is invisible.
    float outline = smoothstep(2.0, 0.5, d) * (1.0 - body) * 0.2 * presence * uTransparent;
    alpha += outline;
    fragColor = vec4(rgb, alpha);
}
