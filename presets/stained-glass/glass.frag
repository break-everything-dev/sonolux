// Stained Glass: Voronoi panes with exact distance to the leading (two-pass
// search: nearest seed, then distance to each neighbouring bisector, the
// method of Inigo Quilez's article "Voronoi borders"), so the
// lead lines are crisp and anti-aliased at any size. Panes take a palette
// colour that varies in broad regions, glow with their own frequency band,
// and are backlit by a slowly wandering sun plus beat sweeps.

// Seed of cell c (cell units), drifting on a small loop.
vec2 seedPos(vec2 c, float T) {
    vec2 h = hash22(c + 0.37);
    float ph = hash12(c + 9.1) * TAU;
    return c + 0.5 + 0.34 * (h - 0.5) * 2.0 * 0.8 + 0.12 * vec2(sin(T + ph), cos(T * 0.8 + ph * 1.3));
}

// Returns (distance to the nearest border, cell id x, cell id y).
vec3 voronoi(vec2 p, float T) {
    vec2 ip = floor(p);
    vec2 fp = p - ip;
    vec2 bestCell = vec2(0.0);
    vec2 bestRel = vec2(0.0);
    float bestD = 1e9;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            vec2 c = ip + vec2(x, y);
            vec2 r = seedPos(c, T) - p;
            float d = dot(r, r);
            if (d < bestD) {
                bestD = d;
                bestRel = r;
                bestCell = c;
            }
        }
    }
    // Seeds stay within the middle ~80% of their cells, so the nearest
    // cell's Voronoi neighbours all lie in its 3x3 block.
    float border = 1e9;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            vec2 c = bestCell + vec2(x, y);
            if (x == 0 && y == 0) {
                continue;
            }
            vec2 r = seedPos(c, T) - p;
            vec2 diff = r - bestRel;
            float l2 = dot(diff, diff);
            if (l2 > 1e-6) {
                border = min(border, dot(0.5 * (bestRel + r), diff / sqrt(l2)));
            }
        }
    }
    return vec3(border, bestCell);
}

void main() {
    vec2 s = centered();
    float px = 2.0 / uResolution.y;               // screen units per pixel
    float T = uMusicTime * 0.12 * p_speed;
    vec4 sw = texelFetch(sweep, ivec2(0, 0), 0);
    float alive = mix(1.0, 0.5, uSilence);

    // Optional rose-window fold (mirror-symmetric wedges).
    vec2 q = s;
    int n = p_symmetry;
    if (n >= 3) {
        float wedge = TAU / float(n);
        float a = atan(q.y, q.x) + PI * 0.5;
        float r = length(q);
        a = abs(mod(a, wedge) - 0.5 * wedge);
        q = r * vec2(cos(a), sin(a));
    }

    float scale = 4.6 / p_cells;                    // cells per screen unit
    vec3 v = voronoi(q * scale, T);
    float dPx = v.x / scale / px;                   // distance to lead, pixels
    vec2 cell = v.yz;
    float h = hash12(cell + 4.2);
    float h2 = hash12(cell + 8.9);

    // Pane colour: broad colour regions plus per-pane variation.
    vec2 cc = (cell + 0.5) / scale;
    float region = noise(cc * 0.9 + uSeed * 7.0) * 0.5 + 0.5;
    float tcol = fract(region * 1.9 + 0.25 * h + uTime * 0.004);
    vec3 glassCol = palette(tcol);

    // The pane's band: a fixed slice of the spectrum, pulsing with it.
    float fx = 0.04 + 0.88 * h2;
    float level = clamp(band(fx - 0.015, fx + 0.015) * 1.2, 0.0, 1.0);
    float pulse = 0.42 + 1.0 * pow(level, 1.2);

    // Backlight: a wandering sun, bass warmth, and the beat sweep.
    vec2 sun = vec2(0.6 * sin(uTime * 0.021 + uSeed * 5.0), 0.45 + 0.2 * sin(uTime * 0.017));
    float back = 0.5 + 0.7 * exp(-dot(s - sun, s - sun) * 0.6) + 0.25 * uBass;
    vec2 sdir = vec2(cos(sw.a), sin(sw.a));
    float front = (sw.r * 2.6 - 1.4) * 1.8;          // sweep position across the window
    float sweepK = exp(-pow((dot(s, sdir) - front) / 0.35, 2.0)) * sw.b * smoothstep(1.6, 0.8, sw.r);
    back += 0.9 * sweepK;

    // Glass texture: gentle thickness variation, darker towards the leading,
    // and a few tiny bubbles.
    float tex = 0.85 + 0.15 * fbm(q * 7.0 + h * 31.0, 2);
    float thick = mix(0.7, 1.0, smoothstep(0.0, 9.0, dPx));
    vec2 bc = floor(q * 90.0);
    vec2 bp = (bc + 0.5 + 0.3 * (hash22(bc) - 0.5)) / 90.0;
    float bubble = step(0.985, hash12(bc + 1.3)) * smoothstep(0.004, 0.0, length(q - bp)) * 0.4;

    vec3 col = glassCol * pulse * back * tex * thick + vec3(bubble) * back * 0.4;
    col *= alive;

    // Lead: dark metal with a soft highlight down its spine; it catches the
    // sweep and the treble as a faint glow.
    float w = 2.4 * p_lead * uResolution.y / 540.0 + 0.6;
    float leadMask = 1.0 - smoothstep(w - 0.6, w + 0.6, dPx);
    float spine = pow(clamp(1.0 - dPx / max(w, 1e-3), 0.0, 1.0), 2.0);
    vec3 leadCol = vec3(0.025) + palette(0.5 * tcol + 0.25) * 0.04
                 + vec3(0.1 + 0.25 * sweepK + 0.12 * uTreble) * spine;
    // Light bleeding round the lead (the "glow" of the leading).
    float bleed = exp(-max(dPx - w, 0.0) / (3.0 * w)) * (0.15 + 0.3 * sweepK);
    col += glassCol * bleed * pulse * 0.25 * (1.0 - leadMask);
    col = mix(col, leadCol, leadMask);

    // Rose window: a round medallion at the hub, ringed with lead, glowing
    // with the bass.
    if (n >= 3) {
        float rr = length(s);
        float rm = 0.085 * (1.0 + 0.0 * uBass);
        float dm = (rr - rm) / px;                        // pixels outside the medallion edge
        vec3 med = palette(fract(0.1 + uTime * 0.01)) * (0.6 + 0.9 * uBass + 0.6 * sweepK) * back
                 * (0.85 + 0.15 * cos(rr / rm * 6.0)) * alive;
        col = mix(col, med, 1.0 - smoothstep(-0.6, 0.6, dm));
        float ring = 1.0 - smoothstep(w - 0.6, w + 0.6, abs(dm));
        col = mix(col, leadCol, ring);
    }

    fragColor = vec4(col, 1.0);
}
