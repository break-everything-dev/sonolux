// Graph: smooth filled spectrum. The fill is brightest just under the rim
// and fades to nothing at the base, so the desktop shows through; the rim
// is a crisp anti-aliased line with a soft glow above it; dots ride the
// high-water mark.

// The very top of the analysed range is usually empty; stop a bit short.
const float SPAN = 0.93;

vec2 curveAt(float u) {
    return texture(curve, vec2(sl_texelCoord(clamp(u, 0.0, 1.0) * SPAN, 512.0), 0.5)).rg;
}

void main() {
    vec2 px = gl_FragCoord.xy;
    float W = uResolution.x;
    float H = uResolution.y;
    float base = 2.0;
    float maxH = max(H * p_height - base - 4.0, 8.0);
    float glowR = 10.0 + 0.03 * H;

    // Nothing above the tallest possible peak (plus glow): skip the work.
    if (px.y > base + maxH + glowR + 12.0) {
        fragColor = vec4(0.0);
        return;
    }

    float u = px.x / W;
    float level = curveAt(u).r;
    float yc = base + level * maxH;
    float slope = (curveAt(u + 1.5 / W).r - curveAt(u - 1.5 / W).r) * maxH / 3.0;
    float d = (px.y - yc) / sqrt(1.0 + slope * slope);

    float alive = 1.0 - uSilence;
    float rest = mix(1.0, 0.4, uSilence);
    float punch = 1.0 + 0.25 * uBeat;
    // Edges of the surface: let the rim fade so the curve doesn't look cut.
    float edge = smoothstep(0.0, 0.03, u) * smoothstep(1.0, 0.97, u);

    // Colour by absolute height: valleys deep, peaks bright.
    float hgt = clamp((px.y - base) / maxH, 0.0, 1.0);
    vec3 fillCol = palette(0.52 + 0.42 * hgt + 0.05 * uMid);
    vec3 rimCol = mix(palette(0.62 + 0.35 * level), vec3(1.0), 0.25 + 0.25 * level);

    float dy = px.y - yc;

    // Fill: fades towards the base, with a little extra light under the rim.
    float fill = 0.0;
    if (d < 0.0) {
        // Fade by absolute height (no streaks under narrow peaks), plus a
        // band of light that hugs the rim.
        float t = clamp((px.y - base) / (maxH * 0.65), 0.0, 1.0);
        fill = pow(t, 1.3) * 0.45 + exp(min(dy, 0.0) / 6.0) * 0.2;
        fill *= p_fill * mix(0.5, 1.0, smoothstep(0.0, 0.2, level)) * rest;
        fill *= smoothstep(0.0, 1.5, -d); // leave the rim to the line
    }

    // Rim line.
    float thick = 1.1 + 0.6 * level;
    float rim = clamp(thick - abs(d) + 0.5, 0.0, 1.0) * mix(0.5, 1.0, edge) * rest;
    rim *= mix(0.6, 1.0, smoothstep(0.0, 0.15, level));

    // Glow: above the rim, stronger where the curve is high. Measured
    // straight up (not along the normal) so steep flanks don't smear it.
    float glow = 0.0;
    if (dy > 0.0) {
        glow = glowFalloff(dy, glowR * 0.25) * smoothstep(glowR, 0.0, dy);
        glow *= (0.08 + 0.35 * level) * punch * alive * edge;
    }

    // High-water dots.
    float dot = 0.0;
    vec3 dotCol = vec3(1.0);
    int n = p_dots;
    // Dots always sit above the curve, so pixels inside the fill skip them.
    if (n > 0 && dy > -4.0) {
        float spacing = W / float(n);
        float k = floor(px.x / spacing);
        float best = 1e9;
        float bestMark = 0.0;
        for (int j = -1; j <= 1; j++) {
            float cx = (k + float(j) + 0.5) * spacing;
            vec2 c = curveAt(cx / W);
            float lift = c.g - c.r;
            if (lift > 0.025 && c.g > 0.05) {
                float cy = base + c.g * maxH + 5.0;
                float dd = length(px - vec2(cx, cy));
                if (dd < best) {
                    best = dd;
                    bestMark = smoothstep(0.025, 0.08, lift) * smoothstep(0.05, 0.15, c.g);
                }
            }
        }
        float r = clamp(spacing * 0.16, 1.2, 2.4);
        dot = (clamp(r - best + 0.5, 0.0, 1.0) * 0.9 + glowFalloff(max(best - r, 0.0), 2.0) * 0.25) * bestMark * alive;
        dotCol = mix(palette(0.8), vec3(1.0), 0.5);
    }

    vec3 rgb = fillCol * fill + rimCol * rim * punch + rimCol * glow + dotCol * dot;
    float a = fill + rim + glow * 0.6 + dot;

    // Window / full-screen only: a faint graph-paper backdrop.
    if (uTransparent < 0.5) {
        float y = px.y / H;
        vec3 bg = palette(0.08) * 0.35 * (1.0 - y) + palette(0.02) * 0.2;
        float grid = 0.0;
        for (int g = 1; g <= 3; g++) {
            float gy = base + maxH * float(g) / 4.0;
            grid += clamp(1.0 - abs(px.y - gy), 0.0, 1.0) * 0.05;
        }
        rgb = rgb + (bg + palette(0.5) * grid) * (1.0 - clamp(a, 0.0, 1.0));
        a = 1.0;
    }
    fragColor = vec4(rgb, clamp(a, 0.0, 1.0));
}
