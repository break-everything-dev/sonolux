// Warp Bloom: reading the music state buffer `music` (written by
// music.frag). Include it only in passes that list `music` in their inputs.
//
// Layout (10 x 1): texels 0-3 track the kick, snare, hi-hat and note as
// (seconds since the last hit, the pulse last frame, strength of the last
// hit, hits so far); texel 4 follows a riser as (build-up 0..1, seconds
// since the drop, size of the drop, seconds the riser has been building);
// texel 5 holds the angle of the
// light lines (now, aimed at, the notes' tilt now, the tilt aimed at);
// texels 6-9 the last four notes as (pitch,
// seconds since, strength, unused), note n in texel 6 + n mod 4.

const int T_KICK = 0;
const int T_SNARE = 1;
const int T_HAT = 2;
const int T_NOTE = 3;
const int T_RISER = 4;
const int T_LINES = 5;
const int T_NOTES = 6;
const int NOTE_SLOTS = 4;

vec4 musicAt(int i) {
    return texelFetch(music, ivec2(i, 0), 0);
}

// True on the one frame a hit starts.
bool hitNow(vec4 tr) {
    return tr.r == 0.0 && uFrame > 0.5;
}

// Envelope of the last hit: its strength, easing out with time constant
// `tau` seconds.
float hitEnv(vec4 tr, float tau) {
    return tr.b * exp(-tr.r / tau);
}

// The angle the light lines are drawn at: their turn plus the notes'
// tilt.
float lineAngle() {
    vec4 st = musicAt(T_LINES);
    return st.r + st.b;
}

// Which way the snare twists: the same way for four snares (two bars of
// a common beat), then the other way, so the picture swings back.
float snareDir(vec4 snare) {
    return mod(floor(snare.a / 4.0), 2.0) < 0.5 ? 1.0 : -1.0;
}

// Where kick number `count` blooms from: near the middle, a new spot for
// each kick.
vec2 bloomCentre(float count) {
    return (hash22(vec2(count, 5.3)) * 2.0 - 1.0) * vec2(0.3 * outAspect(), 0.2);
}

// How far a riser has built up, 0..1: the build-up above the little that
// hiss and plucks leave in a quiet passage, eased so the first steps of a
// riser already show.
float riserWind(vec4 rs) {
    return pow(clamp((rs.r - 0.06) / 0.9, 0.0, 1.0), 0.75);
}

// How long a riser has been building, 0 (just begun) towards 1 (several
// seconds in): it keeps the motion quickening all the way to the drop,
// after the build-up itself has levelled off.
float riserRush(vec4 rs) {
    return 1.0 - exp(-rs.a / 2.5);
}

// How much the drop still colours the picture (1 at the drop, fading over
// the next quarter minute), so the drop looks different from a groove
// that had no build-up.
float dropOpen(vec4 rs) {
    return rs.b * exp(-rs.g / 14.0);
}

// The drop's burst: the size of the drop as its first kick lands, easing
// out in about a third of a second.
float dropBoom(vec4 rs) {
    return rs.b * exp(-rs.g / 0.3);
}
