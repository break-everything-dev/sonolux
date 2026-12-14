// Ink: helpers shared by the preset's passes. The fluid lives on the
// screen in centred units (x in -aspect..aspect, y in -1..1); buffers map
// it through 0..1 uv, whatever their resolution.

float outAspect() {
    return uOutputResolution.x / max(uOutputResolution.y, 1.0);
}

// Simulation time step, seconds (clamped so a stall cannot destabilise it).
float simDt() {
    return clamp(uDelta, 0.0, 1.0 / 30.0);
}

// uv <-> centred coordinates of the output.
vec2 uvToP(vec2 uv) {
    return (uv * 2.0 - 1.0) * vec2(outAspect(), 1.0);
}
vec2 pToUv(vec2 p) {
    return (p / vec2(outAspect(), 1.0)) * 0.5 + 0.5;
}

// Cell size of the current target in centred units.
vec2 cellSize() {
    return vec2(2.0 * outAspect(), 2.0) / uResolution;
}

// Where the beat with index n drops its ink (centred coordinates).
vec2 dropPos(float n) {
    vec2 h = hash22(vec2(n * 1.618 + uSeed * 31.0, 2.7));
    return vec2((h.x * 1.5 - 0.75) * outAspect(), 0.5 + 0.35 * h.y);
}

// The three thread sources (low-mid, mid, high-mid) roam the top of the
// tank on slow paths.
vec2 threadPos(int i) {
    float fi = float(i);
    float t = uMusicTime * 0.5;
    float x = (-0.6 + 0.6 * fi + 0.28 * sin(t * (0.21 + 0.07 * fi) + fi * 2.0)) * outAspect();
    return vec2(x, 0.82 + 0.08 * sin(t * 0.3 + fi));
}

// Ink absorbance for a palette colour: the colour's hue at full strength,
// turned into how much of each channel it absorbs (Beer-Lambert), so inks
// mix subtractively like real dyes.
vec3 inkAbsorb(float t) {
    vec3 raw = palette(t);
    vec3 c = raw / max(max(raw.r, max(raw.g, raw.b)), 0.05);
    // Hue from the normalised colour, plus overall darkness from the raw
    // colour: the palette's deep tones make near-black inks, its light
    // tones pale washes.
    return -log(clamp(c, 0.04, 1.0)) * 0.85 + 0.1 + 0.6 * (1.0 - luma(raw));
}

// Glowing dye for the dark-water look: the palette colour at t, normalised
// so the palette's deep tones still glow, scaled to carry about as much
// "ink" (for buoyancy) as an absorbing dye.
vec3 inkGlow(float t) {
    vec3 c = palette(t);
    return c / max(max(c.r, max(c.g, c.b)), 0.2) * 1.4;
}

// What a source pours in: glowing dye in dark water, absorbance on paper.
vec3 inkDye(float tGlow, float tPaper) {
    return p_paper ? inkAbsorb(tPaper) : inkGlow(tGlow);
}
