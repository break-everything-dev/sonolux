// Bars: rounded bar body with a soft vertical fade, a crisp peak cap and a
// gentle glow. Output is premultiplied; the pass blends additively so the
// glow of neighbouring bars adds up like light.

in vec2 vLocal;
flat in float vHalfW;
flat in float vLen;
flat in float vRadius;
flat in float vPeak;
flat in float vCapH;
flat in float vGlowR;
flat in float vFreq;
flat in float vLevel;
flat in float vMaxLen;

void main() {
    float alive = 1.0 - uSilence;

    // Bar body (pixel-unit signed distance, 1 px anti-aliasing).
    vec2 p = vLocal - vec2(0.0, vLen * 0.5);
    float d = sdRoundBox(p, vec2(vHalfW, vLen * 0.5), vRadius);
    float body = clamp(0.5 - d, 0.0, 1.0);

    // Colour: along the bar (by height) and/or across the screen (by frequency).
    float h = clamp(vLocal.y / vMaxLen, 0.0, 1.0);
    float t = mix(h, vFreq, p_gradient);
    vec3 col = palette(0.42 + 0.58 * t);
    // Lift the top of each bar slightly so tall bars read as lit from inside.
    float tip = smoothstep(vLen - 3.0 * vHalfW, vLen, vLocal.y);
    col = mix(col, palette(min(0.5 + 0.58 * t, 1.0)) * 1.15, 0.35 * tip);

    // Fade towards the base so bars sit lightly on the desktop.
    float fade = mix(0.4, 1.0, smoothstep(0.0, max(vLen, 1.0) * 0.8, vLocal.y));
    // Quiet bars (just dots) are dimmer, and everything rests at silence.
    float presence = mix(0.45, 1.0, smoothstep(0.0, 0.12, vLevel)) * mix(1.0, 0.25, uSilence);
    float a = body * fade * presence;

    // Peak cap.
    float cap = 0.0;
    if (vPeak > 0.0) {
        vec2 q = vLocal - vec2(0.0, vPeak);
        float dc = sdRoundBox(q, vec2(vHalfW, vCapH * 0.5), min(vRadius, vCapH * 0.5));
        cap = clamp(0.5 - dc, 0.0, 1.0) * 0.9 * alive;
    }
    float capT = mix(clamp(vPeak / vMaxLen, 0.0, 1.0), vFreq, p_gradient);
    vec3 capCol = mix(palette(0.5 + 0.5 * capT), vec3(1.0), 0.35);

    // Glow: soft light around the body, strongest near the lit top of loud
    // bars and lifted a little on beats. Kept faint near the base so the gaps
    // between bars stay open.
    float g = 0.0;
    if (vGlowR > 0.0) {
        float r = vGlowR * (0.5 + 0.5 * vLevel);
        float o = max(d, 0.0);
        g = glowFalloff(o, r * 0.3) * smoothstep(r, 0.0, o);
        float upper = mix(0.35, 1.0, smoothstep(0.2, 1.0, vLocal.y / max(vLen, 1.0)));
        g *= (0.06 + 0.22 * vLevel) * upper * (1.0 + 0.6 * uBeat) * alive;
    }

    vec3 rgb = col * a + capCol * cap + col * g;
    float alpha = max(a, cap) + g * 0.6;
    // A faint dark outline (desktop only) keeps the bars legible over light
    // wallpapers; on dark ones it is invisible.
    float outline = smoothstep(2.0, 0.5, d) * (1.0 - body) * 0.2 * presence * uTransparent;
    alpha += outline;
    fragColor = vec4(rgb, alpha);
}
