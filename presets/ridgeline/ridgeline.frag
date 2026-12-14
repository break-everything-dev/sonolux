// Ridgeline: N lines stacked bottom (now) to top (about 4 s ago). Each line
// is a spectrum, mirrored so the bass forms the central peaks and the
// treble tapers into flat shoulders. Each line's area below the curve hides
// the lines behind it (hidden-line removal, front to back). The hidden
// area itself stays transparent on the desktop, with only a faint shadow
// under each line so it reads over bright wallpapers too.

#include "lookup.glsl"

struct Layout {
    float x0;       // left edge of the plot, px
    float w;        // plot width at the front, px
    float y0;       // base of the front line, px
    float spacing;  // vertical distance between lines, px
    float amp;      // tallest peak, px
    int n;          // number of lines
};

Layout ridgeLayout() {
    Layout l;
    float W = uResolution.x;
    float H = uResolution.y;
    l.n = lineCount();
    l.w = W * p_width;
    l.x0 = 0.5 * (W - l.w);
    float amp = H * 0.2 * p_amplitude;
    l.amp = amp * (1.0 + 0.12 * uBass);
    l.y0 = H * 0.05;
    float top = H * 0.97 - amp;
    l.spacing = max((top - l.y0) / float(l.n - 1), 1.0);
    return l;
}

void main() {
    vec2 px = gl_FragCoord.xy;
    Layout l = ridgeLayout();
    float x = (px.x - l.x0) / l.w;
    float halfW = 0.5 * p_thickness;
    float glowR = 4.0 + 2.0 * p_thickness;
    bool opaque = uTransparent < 0.5;
    float rest = mix(1.0, 0.5, uSilence);

    // Only lines that can reach this pixel (base + their tallest point
    // in this column + glow) can draw or hide anything here.
    float tallest = texture(reach, vec2(clamp(x, 0.0, 1.0), 0.5)).r;
    int kMin = max(int(floor((px.y - l.amp * tallest - glowR - 1.0 - l.y0) / l.spacing)), 0);
    int kMax = min(int(ceil((px.y + glowR - l.y0) / l.spacing)), l.n - 1);

    // Outside the plot (the front line is the widest): nothing to draw.
    if (x < -0.01 || x > 1.01) {
        fragColor = opaque ? vec4(palette(0.0), 1.0) : vec4(0.0);
        return;
    }

    vec3 col = vec3(0.0);
    float acc = 0.0;
    for (int k = kMin; k <= kMax; k++) {
        float t = float(k) / float(l.n - 1);
        float base = l.y0 + float(k) * l.spacing;
        float narrow = lineNarrow(t);
        // Line extent on screen (narrower further back), with faded ends.
        float xr = (x - 0.5) / narrow;
        float ends = smoothstep(0.5, 0.47, abs(xr));
        if (ends <= 0.0) {
            continue;
        }
        float amp = l.amp * (1.0 - 0.12 * t);
        vec2 hp = profileAt(abs(xr) * 2.0, k);
        float h = hp.x;
        float yc = base + amp * h;
        // Slope in px per px: d(height)/d(d) * d(d)/dx.
        float slope = hp.y * amp * 2.0 / (narrow * l.w) * sign(xr);
        float dy = px.y - yc;
        float dist = dy / sqrt(1.0 + slope * slope);

        // Brightness: front lines brighter, peaks hotter, a lift on beats
        // for the newest lines.
        float depth = mix(1.0, 0.45, t);
        float lift = 1.0 + 0.5 * uBeat * (1.0 - smoothstep(0.0, 0.25, t));
        // Less white on the desktop: white peaks vanish on light wallpapers.
        float whiten = (0.2 + 0.6 * clamp(h, 0.0, 1.0)) * mix(1.0, 0.55, uTransparent);
        vec3 lc = mix(palette(0.55 + 0.25 * (1.0 - t)), vec3(1.0), whiten);
        // "Now": the newest line glows from the palette's top, so the eye
        // finds the present.
        if (k == 0) {
            lc = mix(palette(0.95), vec3(1.0), 0.25) * 1.3;
        }

        float core = clamp(halfW + 0.5 - abs(dist), 0.0, 1.0) * ends;
        float glow = glowFalloff(max(abs(dist) - halfW, 0.0), 1.5 + 2.0 * h) * smoothstep(glowR, 0.0, abs(dist));
        glow *= (0.08 + 0.35 * clamp(h, 0.0, 1.0)) * ends * (1.0 - uSilence * 0.5);
        float a = clamp(core + glow * 0.6, 0.0, 1.0) * depth * rest * lift;
        vec3 c = lc * (core + glow) * depth * rest * lift;

        col += (1.0 - acc) * c;
        acc += (1.0 - acc) * min(a, 1.0);

        // Below this line: hidden. Add the faint shadow and stop.
        if (dist < -halfW) {
            if (!opaque) {
                float shadow = 0.22 * exp((dist + halfW) / 2.5) * ends * mix(1.0, depth, 0.5);
                acc += (1.0 - acc) * shadow;
            }
            break;
        }
    }

    if (opaque) {
        col += palette(0.0) * (1.0 - acc);
        acc = 1.0;
    }
    fragColor = vec4(col, clamp(acc, 0.0, 1.0));
}
