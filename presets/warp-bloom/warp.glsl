// Warp Bloom: helpers shared by the preset's passes (none of them reads a
// buffer, so every pass may include this file).

// Spark state: 64 x 32 sparks. Rows 0-31 of the `sparks` buffer hold
// (birth time, emitter x, emitter y, kind + seed), rows 32-63 the motion
// of the same spark (velocity x, velocity y, lifetime, palette position).
const int SPARKS_W = 64;
const int SPARK_ROWS = 32;

// Spark kinds, the whole part of the state's alpha (its fraction is the
// spark's seed; 0 means never born).
const float K_KICK = 1.0;   // a ring blown out of the kick's bloom
const float K_SNARE = 2.0;  // a pinwheel flung round by the snare's twist
const float K_HAT = 3.0;    // a glint on the light lines
const float K_NOTE = 4.0;   // a puff where a note pinches the lines
const float K_RISER = 5.0;  // drawn in from the edges by a riser
const float K_DROP = 6.0;   // the drop's burst

// Frames' worth of time since the last frame (1 at 60 fps), clamped so a
// stall never makes the trails jump.
float frameScale() {
    return clamp(uDelta * 60.0, 0.25, 4.0);
}

// Aspect ratio of the picture (buffer passes have their own uAspect).
float outAspect() {
    return uOutputResolution.x / max(uOutputResolution.y, 1.0);
}

// Centred coordinates (x in -aspect..aspect, y in -1..1) back to 0..1 uv.
vec2 toUv(vec2 p) {
    return (p / vec2(uAspect, 1.0)) * 0.5 + 0.5;
}

// The two light lines run along x of a frame turned by `angle`; along
// them, 0..1 maps to q.x = -1.1..1.1 aspect. They sit LINE_GAP above and
// below the middle.
const float LINE_GAP = 0.22;

vec2 toLines(vec2 p, float angle) {
    return rot(-angle) * p;
}

vec2 fromLines(vec2 q, float angle) {
    return rot(angle) * q;
}

float lineQx(float x) {
    return (x - 0.5) * 2.2 * outAspect();
}

// Where a note pinches the lines (0..1 along them), set by its pitch like
// a key on a keyboard: low notes on the left, high on the right. The
// range covers the piano's middle octaves on the spectrum's axis.
float keyX(float pitch) {
    return 0.15 + 0.7 * clamp((pitch - 0.33) / 0.27, 0.0, 1.0);
}

// A note's colour (palette position) by its pitch: low notes in the cool
// accent, higher ones through the hot end. The stretch between them is
// skipped: with most palettes it is a greyish blend.
float noteHue(float pitch) {
    float k = clamp((pitch - 0.33) / 0.27, 0.0, 1.0);
    return k < 0.3 ? 0.47 + 0.2 * k : 0.78 + 0.22 * (k - 0.3) / 0.7;
}

// Spark position (centred coordinates) at `age` seconds: launched from
// its emitter with its own velocity, slowed by drag (hard for a kick's
// ring, so it opens fast and hangs like a flower); flung sparks are
// pulled gently down.
vec2 sparkPos(vec4 s, vec4 m, float age) {
    float kind = floor(s.a);
    float drag = kind == K_KICK || kind == K_NOTE ? 3.0 : (kind == K_DROP ? 2.0 : 1.2);
    float travel = (1.0 - exp(-drag * age)) / drag;
    vec2 p = s.gb + m.xy * travel;
    if (kind == K_KICK || kind == K_SNARE || kind == K_DROP) {
        p.y -= 0.12 * age * age;
    }
    return p;
}

// Spark colour: its palette position; hat glints run towards white, and
// a kick's ring and a snare's bar a little, so they show over lines of
// their own colour.
vec3 sparkColour(vec4 s, vec4 m) {
    vec3 c = palette(m.w);
    float kind = floor(s.a);
    return mix(c, vec3(1.0), kind == K_HAT ? 0.55 : (kind == K_KICK ? 0.3 : (kind == K_SNARE ? 0.25 : 0.0)));
}

// The light lines' height (in the lines' frame) at 0..1 along them: the
// stereo waveform, tapered towards the ends. `upper` picks the left
// channel's line above the middle, else the right's below.
float lineWave(float x, bool upper) {
    float taper = smoothstep(0.0, 0.15, x) * smoothstep(1.0, 0.85, x);
    float amp = 0.22 * (0.5 + 0.5 * uEnergy) * taper;
    return upper ? LINE_GAP + amp * waveL(x) : -LINE_GAP + amp * waveR(x);
}
