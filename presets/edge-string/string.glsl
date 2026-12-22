// Edge String: helpers shared by the passes: reading the music state
// buffer `music` (written by music.frag) and where on the frame each kind
// of hit plucks the string. Include it only in passes that list `music` in
// their inputs.
//
// Layout of `music` (8 x 1): texels 0-3 track the kick, snare, hi-hat and
// note as (seconds since the last hit, the pulse last frame, strength of
// the last hit, hits so far); texel 4 follows a riser as (build-up 0..1,
// seconds since the drop, size of the drop, phase of the riser's hum).
// The trackers and the riser follow Ink's (adapted within Sonolux).
#include "edge.glsl"

const int S_KICK = 0;
const int S_SNARE = 1;
const int S_HAT = 2;
const int S_NOTE = 3;
const int S_RISER = 4;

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

// How taut a riser has pulled the string, 0..1: the build-up above the
// little that hiss and plucks leave in a quiet passage, eased so the first
// steps of a riser already show.
float riserTension(vec4 rs) {
    return pow(clamp((rs.r - 0.06) / 0.9, 0.0, 1.0), 0.75);
}

// How much livelier the string stays after a drop (1 at the drop, fading
// over the next quarter minute), so the drop looks different from a groove
// that had no build-up.
float dropOpen(vec4 rs) {
    return rs.b * exp(-rs.g / 14.0);
}

// The drop itself: the size of the drop on the frame its first kick lands.
float dropRelease(vec4 rs) {
    return rs.b * exp(-rs.g / 0.05);
}

// t (edge.glsl) of the point a fraction `f` along one side of the frame:
// side 0 bottom and 2 top (f from left to right), 1 right and 3 left (f
// from the bottom up).
float sideT(int side, float f, vec2 res) {
    float p = edgePerimeter(res);
    if (side == 0) {
        return f * res.x / p;
    }
    if (side == 1) {
        return (res.x + f * res.y) / p;
    }
    if (side == 2) {
        return (2.0 * res.x + res.y - f * res.x) / p;
    }
    return (2.0 * res.x + 2.0 * res.y - f * res.y) / p;
}

// A note's place on the keyboard, 0..1: about 200 Hz to 1.5 kHz, where
// most melodies sit (as in Ripples).
float pitchKey(float pitch) {
    return clamp((pitch - 0.33) / 0.29, 0.0, 1.0);
}

// Where along the top edge (0 left .. 1 right) a note plucks: low notes on
// the left, high notes on the right, like keys on a keyboard.
float noteX(float pitch) {
    return 0.18 + 0.64 * pitchKey(pitch);
}

// The colour of a note on that keyboard: the palette from its low end
// (left) to its high end (right), so a melody colours the top edge.
vec3 keyColour(float x) {
    return palette(clamp(0.05 + 0.85 * (x - 0.18) / 0.64, 0.0, 0.95));
}

// Pulls x (0..1 along the bottom edge) towards the side of the stereo
// balance `bal` (-1 left .. 1 right), by `p_follow` (as in Ripples).
float followSound(float x, float bal) {
    float target = bal > 0.0 ? 0.5 + 0.5 * x : 0.5 * x;
    return mix(x, target, clamp(abs(bal) * p_follow, 0.0, 1.0));
}
