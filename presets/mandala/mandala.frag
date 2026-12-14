// Mandala: five rings of almond-shaped petals drawn as fine outlines with a
// faint inner wash, a centre vein and a nested inner outline. Each ring is
// one band (outer = bass ... inner = treble), has its own symmetry and
// turns its own way. Rings are composited front (inner) to back (outer);
// a petal's inside hides the lines behind it but stays see-through, so the
// figure reads as cut paper over any wallpaper. A faint dark halo around
// the lines keeps pastel colours legible over bright wallpapers.

in vec2 vPx;

const int LAYERS = 5;

float mandalaRadius() {
    return 0.47 * min(uResolution.x, uResolution.y) * p_size;
}

// Band level for ring k (0 = outer/bass .. 4 = inner/treble).
float ringLevel(int k) {
    if (k == 0) return uBass;
    if (k == 1) return uLowMid;
    if (k == 2) return uMid;
    if (k == 3) return uHighMid;
    return uTreble;
}

// One ring's coverage at this pixel: x = outline, y = inner wash, z =
// occlusion (inside), w = dark halo; the sign-free distance in px is
// returned through `dist` for the glow.
vec4 petalRing(vec2 p, float R, int k, float level, out float dist) {
    // Per-ring design: petal count, base radius, length, width (all in
    // units of R), and turning direction.
    float counts[LAYERS] = float[](8.0, 12.0, 16.0, 24.0, 12.0);
    float bases[LAYERS] = float[](0.20, 0.15, 0.11, 0.075, 0.045);
    float lens[LAYERS] = float[](0.56, 0.42, 0.31, 0.21, 0.13);
    float widths[LAYERS] = float[](0.17, 0.12, 0.075, 0.042, 0.032);
    float dirs[LAYERS] = float[](1.0, -1.0, 1.0, -1.0, 1.0);
    float offsets[LAYERS] = float[](0.0, 0.5, 0.0, 0.5, 0.25);

    float n = counts[k];
    float sector = TAU / n;
    float beat = uBeat * p_bloom_amount;
    // Bud at silence, open with the band, a little further on each beat.
    float open = mix(0.55, 1.0, 1.0 - uSilence) * (0.62 + 0.52 * level) * (1.0 + 0.10 * beat);
    float r0 = bases[k] * R;
    float len = lens[k] * R * open;
    float w = widths[k] * R * (0.85 + 0.25 * level + 0.15 * beat);

    float spin = dirs[k] * uMusicTime * 0.035 * p_spin / (1.0 + 0.25 * float(k)) + 0.07 * sin(uTime * 0.05);
    float th = atan(p.y, p.x) + spin + offsets[k] * sector + 0.5 * PI;
    float a = mod(th + 0.5 * sector, sector) - 0.5 * sector;
    float r = length(p);
    vec2 q = r * vec2(cos(a), sin(a));       // petal axis along +x

    float t = (q.x - r0) / max(len, 1.0);
    float d;
    if (t <= 0.0) {
        d = length(q - vec2(r0, 0.0));
    } else if (t >= 1.0) {
        d = length(q - vec2(r0 + len, 0.0));
    } else {
        // Almond: widest a little below the middle, pointed at both ends;
        // never wider than the gap to the neighbouring petal.
        float hw = w * pow(sin(PI * pow(t, 0.8)), 0.85);
        hw = min(hw, 0.92 * q.x * sin(0.5 * sector));
        d = abs(q.y) - hw;
    }
    // Distances are in pixels with a gradient close to 1, so a fixed 1 px
    // edge anti-aliases well and needs no derivatives (rings are skipped
    // per pixel, so derivatives would sit in divergent control flow).
    const float fw = 1.0;
    float lw = 0.5 * p_line * (k == 0 ? 1.15 : 1.0);
    float line = 1.0 - smoothstep(lw - 0.5 * fw, lw + 0.5 * fw, abs(d));

    // Nested inner outline and centre vein, for line-art detail.
    float inner = 0.0;
    if (t > 0.18 && t < 0.86) {
        float ti = (t - 0.18) / 0.68;
        float hwi = 0.5 * w * pow(sin(PI * pow(ti, 0.8)), 0.85);
        hwi = min(hwi, 0.5 * q.x * sin(0.5 * sector));
        float di = abs(q.y) - hwi;
        inner = (1.0 - smoothstep(0.4 * lw - 0.5, 0.4 * lw + 0.5, abs(di))) * 0.55;
    }
    float vein = 0.0;
    if (k < 3 && t > 0.08 && t < 0.7) {
        vein = (1.0 - smoothstep(0.3 * lw, 0.3 * lw + 1.0, abs(q.y))) * 0.35 * smoothstep(0.7, 0.3, t);
    }

    float inside = (t > 0.0 && t < 1.0) ? 1.0 - smoothstep(-0.5 * fw, 0.5 * fw, d) : 0.0;
    // Wash: brighter towards the tip, like light caught in a petal.
    float wash = inside * (0.03 + 0.12 * smoothstep(0.1, 1.0, t)) * (0.6 + 0.6 * level);
    float halo = glowFalloff(max(abs(d) - lw, 0.0), 1.6) * smoothstep(6.0, 0.0, abs(d) - lw);
    dist = abs(d) - lw;
    return vec4(max(line, max(inner, vein)), wash, inside, halo);
}

void main() {
    vec2 p = vPx;
    float R = mandalaRadius();
    float r = length(p);
    bool opaque = uTransparent < 0.5;
    float rest = mix(1.0, 0.55, uSilence);
    float hueDrift = 0.03 * sin(uTime * 0.04);

    vec3 col = vec3(0.0);
    float alpha = 0.0;
    float T = 1.0;   // how much of what lies behind still shows

    // Centre jewel: a small disc with a ring, breathing with the bass.
    {
        float jr = R * (0.03 + 0.008 * uBass + 0.006 * uBeat);
        float d = r - jr;
        float fw = max(fwidth(d), 1e-3);
        float disc = 1.0 - smoothstep(-fw, fw, d);
        float ring = 1.0 - smoothstep(0.5 * p_line - 0.5 * fw, 0.5 * p_line + 0.5 * fw, abs(r - jr * 1.7));
        vec3 c = mix(palette(0.62 + hueDrift), vec3(1.0), 0.35);
        float a = (disc * 0.75 + ring * 0.8) * rest;
        col += T * c * a;
        alpha += T * a;
        T *= 1.0 - max(disc, ring) * 0.9;
    }

    // Radial span of each ring (base radius .. longest possible petal, in
    // units of R) plus a margin for lines and glow: rings that can't reach
    // this pixel are skipped.
    float spanLo[LAYERS] = float[](0.20, 0.15, 0.11, 0.075, 0.045);
    float spanHi[LAYERS] = float[](0.20 + 0.56 * 1.32, 0.15 + 0.42 * 1.32, 0.11 + 0.31 * 1.32,
        0.075 + 0.21 * 1.32, 0.045 + 0.13 * 1.32);
    float margin = 12.0 + p_line;
    for (int k = LAYERS - 1; k >= 0; k--) {
        if (r < spanLo[k] * R - margin || r > spanHi[k] * R + margin) {
            continue;
        }
        float level = ringLevel(k);
        float dist;
        vec4 c = petalRing(p, R, k, level, dist);
        float hue = 0.08 + 0.21 * float(k) + 0.1 * level + hueDrift;
        // Less white on the desktop, where pale lines vanish on light wallpapers.
        vec3 lineCol = mix(palette(hue), vec3(1.0), (0.15 + 0.25 * level) * mix(1.0, 0.4, uTransparent));
        vec3 washCol = palette(hue + 0.08);
        float glow = glowFalloff(max(dist, 0.0), 2.0 + 2.0 * level) * smoothstep(10.0, 0.0, dist)
            * (0.08 + 0.22 * level) * (1.0 + 0.6 * uBeat) * (1.0 - uSilence);

        float lineA = c.x * rest * mix(0.7, 1.0, level);
        float washA = c.y * rest * mix(1.0, 0.6, uTransparent);
        // Premultiplied layer: line over wash, plus glow light.
        vec3 lc = lineCol * lineA + washCol * washA * (1.0 - lineA) + lineCol * glow;
        float la = lineA + washA * (1.0 - lineA) + glow * 0.5;
        // Dark halo (alpha only) separates the lines from bright wallpapers.
        float shade = opaque ? 0.0 : c.w * 0.26 * rest * (1.0 - lineA);
        col += T * lc;
        alpha += T * min(la + shade, 1.0);
        T *= (1.0 - min(la, 1.0)) * (1.0 - 0.85 * c.z);
        if (T < 0.01) {
            break;
        }
    }

    // Outer rosary: a ring of small dots that twinkle with the treble and
    // swell on beats.
    {
        float n = 48.0;
        float sector = TAU / n;
        float th = atan(p.y, p.x) - uMusicTime * 0.012 * p_spin;
        float idx = floor(th / sector + 0.5);
        float a = th - idx * sector;
        float rr = R * (0.84 + 0.03 * uBeat * p_bloom_amount);
        vec2 q = r * vec2(cos(a), sin(a)) - vec2(rr, 0.0);
        float tw = 0.6 + 0.4 * sin(uTime * 3.0 + hash11(mod(idx, n)) * TAU) * uTreble;
        float dr = R * (0.008 + 0.005 * uBeat) + 0.6;
        float d = length(q) - dr;
        float fw = max(fwidth(d), 1e-3);
        float dotA = (1.0 - smoothstep(-0.5 * fw, 0.5 * fw, d)) * tw * rest * mix(0.5, 1.0, uTreble);
        vec3 c = mix(palette(0.7 + hueDrift), vec3(1.0), 0.3);
        col += T * c * dotA;
        alpha += T * dotA;
    }

    if (opaque) {
        // Window / full-screen: deep, slightly tinted night behind the bloom.
        vec3 bg = palette(0.72) * 0.06 + palette(0.05) * 0.05 * exp(-r / R * 1.5) * (1.0 + uBass);
        col += bg * (1.0 - alpha);
        alpha = 1.0;
    }
    fragColor = vec4(col, clamp(alpha, 0.0, 1.0));
}
