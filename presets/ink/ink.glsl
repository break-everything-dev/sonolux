// Ink: helpers shared by the preset's passes. The fluid lives on the
// screen in centred units (x in -aspect..aspect, y in -1..1); buffers map
// it through 0..1 uv, whatever their resolution.
//
// What the music does, so that it can be seen (all of it through the
// water itself: forces, and where and in what colour ink goes in):
// * kick: a big drop plunges in from the surface, a jet that rolls into a
//   mushroom plume and shoves the ink below it aside;
// * snare: a whirl spins up in the middle of the tank and winds a bright
//   slash of pale ink into an S;
// * hi-hat: glitter sparkles across the ink;
// * note: a bead of ink drops in at the surface where its pitch sits
//   (low notes on the left, high on the right, like keys) in the pitch's
//   own colour, with a glint, so a melody falls as strings of beads;
// * bass, mids and treble: three threads of their own colour keep pouring;
// * riser: the tank starts to boil, step by step: bubbles rise from the
//   floor, more of them and from higher up as it builds, and the water
//   churns and glows from below (notes glint clear on top), until the
//   drop's first kick bursts the froth upwards in a great bloom and the
//   boiled ink clears;
// * after a riser: the drops are bigger and come in the palette's light
//   end, so the drop looks different from the groove before it.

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

// Where kick n drops its ink: somewhere along the surface, each drop well
// away from the one before (a golden-ratio walk across the width).
vec2 dropPos(float n) {
    float x = fract(n * 0.618034 + uSeed);
    vec2 h = hash22(vec2(n * 1.618 + uSeed * 31.0, 2.7));
    return vec2((x * 1.5 - 0.75 + 0.08 * (h.x - 0.5)) * outAspect(), 0.62 + 0.22 * h.y);
}

// Where snare n spins its whirl: in the middle depths, away from the
// surface where the drops land.
vec2 whirlPos(float n) {
    vec2 h = hash22(vec2(n * 2.414 + uSeed * 17.0, 5.3));
    return vec2((h.x * 1.2 - 0.6) * outAspect(), -0.3 + 0.55 * h.y);
}

// Where a note of this pitch drops its bead: across the surface like
// keys on a keyboard, about 200 Hz (left) to 1.2 kHz (right), where most
// melodies sit.
float noteKey(float pitch) {
    return clamp((pitch - 0.3) / 0.26, 0.0, 1.0);
}
vec2 notePos(float pitch) {
    return vec2((-0.85 + 1.7 * noteKey(pitch)) * outAspect(), 0.8);
}

// Palette coordinate of a note's ink: low notes in the palette's middle,
// high notes at its light end.
float noteHue(float pitch) {
    return 0.3 + 0.55 * noteKey(pitch);
}

// The three thread sources (low-mid, mid, high-mid) roam the top of the
// tank on slow paths.
vec2 threadPos(int i) {
    float fi = float(i);
    float t = uMusicTime * 0.5;
    float x = (-0.6 + 0.6 * fi + 0.28 * sin(t * (0.21 + 0.07 * fi) + fi * 2.0)) * outAspect();
    return vec2(x, 0.82 + 0.08 * sin(t * 0.3 + fi));
}

// A divergence-free whirl round c, counter-clockwise, with peak speed 1 at
// |p - c| = R / sqrt(2). Being divergence-free, it survives the pressure
// projection whole: the water spins at once instead of only being pushed.
vec2 swirlAt(vec2 p, vec2 c, float r) {
    vec2 d = p - c;
    return vec2(-d.y, d.x) * exp(-dot(d, d) / (r * r)) * (2.33 / r);
}

// A downward jet at c (peak speed about 2 at c): two whirls side by side
// turning against each other, which is how a falling drop rolls into a
// mushroom plume. Negate it for an upward jet.
vec2 plungeAt(vec2 p, vec2 c, float r) {
    float d = 0.75 * r;
    return swirlAt(p, c + vec2(d, 0.0), r) - swirlAt(p, c - vec2(d, 0.0), r);
}

// A riser's bubbles: sources on a grid of cells in the lower tank. In
// each time slot a cell bubbles when its hash is under the build-up, and
// only cells below a level that climbs with the build-up take part, so the
// boiling spreads and climbs step by step as the riser grows. Returns the
// strength of the bubble covering p (0 outside one) for a build-up `wind`
// (0..1).
float fizzTop(float wind) {
    return -0.8 + 0.72 * wind;
}
float fizzAt(vec2 p, float wind, float radius) {
    float top = fizzTop(wind);
    if (wind <= 0.03 || p.y > top + 0.12) {
        return 0.0;
    }
    vec2 cellSz = vec2(0.13, 0.2);
    vec2 cell = floor((p + vec2(outAspect(), 1.0)) / cellSz);
    float slot = floor(uTime * 6.0 + hash12(cell + 0.5) * 3.0);
    vec3 h = hash33(vec3(cell + uSeed * 11.0, slot));
    vec2 src = (cell + 0.25 + 0.5 * h.xy) * cellSz - vec2(outAspect(), 1.0);
    // A few cells bubble from the first step of a riser on.
    float on = step(h.z, 0.04 + 0.56 * wind) * step(src.y, top);
    vec2 d = p - src;
    return on * exp(-dot(d, d) / (radius * radius));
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
