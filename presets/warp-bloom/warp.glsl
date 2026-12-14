// Warp Bloom: helpers shared by the preset's passes.

const int SPARKS_W = 64;

// Frames' worth of time since the last frame (1 at 60 fps), clamped so a
// stall never makes the trails jump.
float frameScale() {
    return clamp(uDelta * 60.0, 0.25, 4.0);
}

// Centred coordinates (x in -aspect..aspect, y in -1..1) back to 0..1 uv.
vec2 toUv(vec2 p) {
    return (p / vec2(uAspect, 1.0)) * 0.5 + 0.5;
}

// Spark lifetime in seconds, from its seed.
float sparkLife(float seed) {
    return mix(0.7, 1.9, hash11(seed * 91.7));
}

// Spark position (centred coordinates) at `age` seconds: launched from the
// emitter in a random direction, slowed by drag and pulled gently down.
vec2 sparkPos(vec4 s, float age) {
    vec2 h = hash22(vec2(s.a * 113.0, 7.0));
    float ang = h.x * TAU;
    float speed = mix(0.4, 1.8, h.y) * (0.7 + 0.5 * fract(s.a * 37.0));
    const float drag = 1.2;
    float travel = (1.0 - exp(-drag * age)) / drag;
    vec2 p = s.gb + vec2(cos(ang), sin(ang)) * speed * travel;
    p.y -= 0.12 * age * age;
    return p;
}

// Spark colour, chosen per spray so each burst has one colour family: the
// cool accent (palette middle) or the hot end (top quarter). The stretch
// between them is skipped: with most palettes it is a greyish blend, and
// it is what turned the trails muddy.
vec3 sparkColour(vec4 s) {
    float family = hash11(floor(s.r * 3.0) + 0.37);
    float v = hash11(s.a * 17.0);
    float t = family < 0.4 ? 0.47 + 0.06 * v : 0.78 + 0.22 * fract(family * 3.1 + 0.3 * v);
    return palette(t);
}
