// Hyperspace: shared flight model, state layout and projection.
//
// Stars sit in a cylinder around the flight axis, spread over HS_DEPTH units
// ahead of the camera. The ship's position along the axis comes from the
// flight buffer (integrated speed, wrapped to HS_DEPTH so precision never
// degrades). A star's streak runs from where it is now to where it was a
// "shutter" ago, so streaks lengthen with speed, and the kick's warp and a
// riser's build-up stretch them further towards the vanishing point.

const float HS_DEPTH = 24.0;
const float HS_NEAR = 0.25;

// Layout of the flight buffer (one row of S_BEACONS + BEACONS texels,
// written by flight.frag; keep its size in preset.toml in step):
// 0: (distance travelled, wrapped; speed; cruising speed; roll angle)
// 1: (heading: the stereo balance, slowly smoothed; riser build-up 0..1;
//     openness after a riser 0..1; how much riser the last kick released)
// 2-5: kick, snare, hi-hat and note trackers: (seconds since the last hit,
//      the pulse last frame, strength of the last hit, hits so far)
// 6: (slow energy, slow bass, which way the latest snare twists, 0)
// 7..: one beacon per recent note: (its depth when struck, place on the
//      keyboard 0..1, seconds since the note, its strength)
const int S_FLIGHT = 0;
const int S_MOTION = 1;
const int S_KICK = 2;
const int S_SNARE = 3;
const int S_HAT = 4;
const int S_NOTE = 5;
const int S_LEVELS = 6;
const int S_BEACONS = 7;
const int BEACONS = 8;

vec4 hsState(int i) {
    return texelFetch(flight, ivec2(i, 0), 0);
}

vec4 hsFlight() {
    return hsState(S_FLIGHT);
}

// Smoothed stereo balance, -1 (left) .. 1 (right).
float hsSteer() {
    return hsState(S_MOTION).r;
}

// Envelope of a tracked hit (texel 2-5): its strength, fading with time
// constant `tau` seconds.
float hsHit(vec4 tr, float tau) {
    return tr.b * exp(-tr.r / tau);
}

// The kick's warp: how far each kick stretches the stars towards the
// vanishing point (0 = round points), more for a while after a riser (the
// drop hits harder). The kick that releases a riser jumps further, but
// only for an instant, so the drop's next beats land on a clear field.
float hsWarp(vec4 kick, vec4 motion) {
    return p_warp * (hsHit(kick, 0.13) * (1.4 + 1.0 * motion.z) + hsHit(kick, 0.07) * 3.0 * motion.w);
}

// Which way the latest snare twists the field: 1 or -1.
float hsSnareDir() {
    return hsState(S_LEVELS).z;
}

// Where a note sits on the keyboard (0 low .. 1 high): about 200 Hz to
// 1 kHz, where most melodies are, from its place on the spectrum axis.
float hsKey(float pitch) {
    return clamp((pitch - 0.33) / 0.25, 0.0, 1.0);
}

// Vanishing point (screen units), gently steering, and turning towards the
// speaker the sound comes from.
vec2 hsCentre() {
    float t = uMusicTime * 0.05;
    vec2 wander = vec2(0.12 * sin(t * 1.3 + uSeed * 6.0), 0.07 * sin(t * 0.9 + 1.0));
    vec2 follow = vec2(0.35 * p_steer * hsSteer() * min(uAspect, 2.0), 0.0);
    return (wander + follow) * (1.0 - 0.5 * uSilence);
}

float hsFocal() {
    return 0.9;
}

// Star position on screen (units: y -1..1) for lateral position q and depth z.
vec2 hsProject(vec2 q, float z) {
    return hsCentre() + q * hsFocal() / max(z, 1e-3);
}
