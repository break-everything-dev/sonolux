// Ink: reading the music state buffer `music` (written by music.frag).
// Include it only in passes that list `music` in their inputs.
//
// Layout (8 x 1): texels 0-3 track the kick, snare, hi-hat and note as
// (seconds since the last hit, the pulse last frame, strength of the last
// hit, hits so far); texel 4 follows a riser as (build-up 0..1, seconds
// since the drop, size of the drop, unused); texel 5 holds the pitch of
// the last note (r).

const int T_KICK = 0;
const int T_SNARE = 1;
const int T_HAT = 2;
const int T_NOTE = 3;
const int T_RISER = 4;
const int T_PITCH = 5;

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

// How far a riser has built up, 0..1: the build-up above the little that
// hiss and plucks leave in a quiet passage, eased so the first steps of a
// riser already show.
float riserWind(vec4 rs) {
    return pow(clamp((rs.r - 0.06) / 0.9, 0.0, 1.0), 0.75);
}

// How open the water stays after a drop (1 at the drop, fading over the
// next quarter minute), so the drop looks different from a groove that had
// no build-up.
float dropOpen(vec4 rs) {
    return rs.b * exp(-rs.g / 14.0);
}

// The drop itself: the size of the drop on the frame its first kick
// lands, gone within a few frames, so that kick plunges in the hardest.
float dropRelease(vec4 rs) {
    return rs.b * exp(-rs.g / 0.05);
}
