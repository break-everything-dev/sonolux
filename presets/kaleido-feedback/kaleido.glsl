// Kaleido Feedback: helpers shared by the preset's passes.

// Frames' worth of time since the last frame (1 at 60 fps), clamped so a
// stall never makes the tunnel jump.
float frameScale() {
    return clamp(uDelta * 60.0, 0.25, 4.0);
}

// Centred coordinates (x in -aspect..aspect, y in -1..1) back to 0..1 uv.
vec2 toUv(vec2 p) {
    return (p / vec2(uAspect, 1.0)) * 0.5 + 0.5;
}

float mirrorCount() {
    return float(clamp(p_mirrors, 3, 12));
}

// Fold p into one mirrored slice of an n-way kaleidoscope. The result's
// angle lies in 0..PI/n, so mirrored neighbours meet seamlessly.
vec2 kaleido(vec2 p, float n) {
    float sector = TAU / n;
    float a = mod(atan(p.y, p.x), sector);
    a = abs(a - 0.5 * sector);
    return length(p) * vec2(cos(a), sin(a));
}

// Signed distance to a regular polygon with n sides and circumradius R
// (exact inside, a close bound outside; good enough for soft outlines).
float sdPolygon(vec2 p, float n, float R) {
    float b = TAU / n;
    float a = mod(atan(p.y, p.x) + 0.5 * b, b) - 0.5 * b;
    return length(p) * cos(a) - R * cos(PI / n);
}

// The shape family: triangle, square, pentagon, hexagon or a soft flower.
float sdShape(vec2 p, int kind, float R) {
    if (kind == 4) {
        float a = atan(p.y, p.x);
        return length(p) - R * (0.85 + 0.15 * cos(6.0 * a));
    }
    return sdPolygon(p, float(kind + 3), R);
}

// Outline intensity for a distance d and half width w (in p units).
float outline(float d, float w) {
    float x = d / w;
    return exp(-x * x);
}

// Time since the last beat as 0..1 over the beat pulse (uBeat = (1 - x)^2).
float beatPhase() {
    return 1.0 - sqrt(clamp(uBeat, 0.0, 1.0));
}

// A filled "glass" shape: a soft translucent body that brightens towards
// its rim, plus a bright outline. d is the shape's signed distance.
float glassShape(float d, float R, float w) {
    float inside = smoothstep(w, -w, d);
    float body = inside * (0.18 + 0.5 * smoothstep(-R * 0.8, 0.0, d));
    return body + outline(d, w);
}

// The burst of shapes for the current beat, evaluated at a folded point f
// (so it is mirrored like everything else). `w` is the outline half width;
// `combMix` 1 draws only the comb's moments (for the feedback), 0 the whole
// continuous expansion (the crisp overlay). Returns light (rgb).
vec3 burst(vec2 f, float w, float combMix) {
    float x = beatPhase();
    float alive = 1.0 - uSilence;
    float id = uBeatCount;
    int kind = int(floor(hash11(id + 0.5) * 5.0)) % 5;
    float spin = hash11(id + 7.3) * TAU + 0.8 * x;
    // A comb over the beat phase: the expanding shape flashes on a few short
    // moments, so the tunnel carries off distinct nested copies rather than
    // one smeared trail.
    float comb = pow(0.5 + 0.5 * cos(x * TAU * 3.0), 4.0);
    float strength = pow(1.0 - x, 1.2) * (0.6 + 0.8 * uEnergy) * alive * mix(1.0, comb, combMix);
    if (strength <= 0.001) {
        return vec3(0.0);
    }
    vec3 col = palette(fract(id * 0.618 + 0.03 * uTime));
    float R = mix(0.08, 0.7, easeOutCubic(x)) * (1.0 + 0.25 * uBass);
    float d = sdShape(rot(spin) * f, kind, R);
    return col * glassShape(d, R, w) * strength;
}

// Satellites: shapes that always live in the slice, sized by the low-mid,
// mid and high-mid bands. They swing between the slice's mirror edges, so
// they meet their own reflections, and the tunnel spins their trails into
// coloured arms. Returns light (rgb).
vec3 satellites(vec2 f, float w) {
    float t = uMusicTime * p_speed;
    float n = mirrorCount();
    float sector = PI / n;
    float bands[3] = float[3](uLowMid, uMid, uHighMid);
    int count = 1 + int(floor(p_complexity * 2.0 + 0.5));
    vec3 light = vec3(0.0);
    for (int i = 0; i < 3; i++) {
        if (i >= count) {
            break;
        }
        float fi = float(i);
        float ang = sector * (0.5 + 0.5 * sin(t * (0.37 + 0.11 * fi) + fi * 2.0));
        float rad = 0.22 + 0.2 * fi + 0.08 * sin(t * 0.23 + fi);
        vec2 c = rad * vec2(cos(ang), sin(ang));
        float e = bands[i];
        float R = (0.035 + 0.02 * fi) * (0.6 + 1.2 * e);
        int kind = (i * 2 + int(floor(t * 0.05))) % 5;
        float d = sdShape(rot(t * (0.6 + 0.3 * fi)) * (f - c), kind, R);
        vec3 col = palette(fract(0.25 + 0.3 * fi + 0.02 * uTime + 0.04 * t));
        vec3 s = col * glassShape(d, R, w) * (0.25 + 0.9 * e);
        light = luma(s) > luma(light) ? s : light;
    }
    return light * (1.0 - 0.6 * uSilence);
}

// A faint ring of glass petals that is always fed into the tunnel near its
// centre, pulsing out a new copy about once a second. The tunnel carries the
// copies outwards as nested, slowly turning rings, so quiet passages never
// go black and louder ones have something to build on. f is folded.
vec3 basePattern(vec2 f, float w) {
    float n = mirrorCount();
    float sector = PI / n;
    float phase = uTime * 0.9;
    float comb = pow(0.5 + 0.5 * cos(phase * TAU), 3.0);
    vec2 c = 0.2 * vec2(cos(0.5 * sector), sin(0.5 * sector));
    float R = 0.06 + 0.015 * uBass;
    float d = sdShape(rot(0.3 * uTime) * (f - c), 4, R);
    float ring = outline(length(f) - 0.12, w);
    vec3 col = palette(fract(0.5 + 0.03 * uTime + 0.15 * floor(phase)));
    return col * (glassShape(d, R, w) * 1.0 + ring * 0.4) * comb;
}
