// Shared by the wormhole passes.

// The travelled distance wraps every PERIOD units (about an hour of loud
// music); the tunnel's path is periodic in it, so only fine wall texture
// can jump, and very rarely.
const float PERIOD = 65536.0;

// Layout of the state buffer (one row of S_LAMPS + LAMPS texels, written
// by travel.frag; keep its size in preset.toml in step):
// 0: (distance, slow energy, slow bass, roll angle)
// 1-4: kick, snare, hi-hat and note trackers: (seconds since the last hit,
//      the pulse last frame, strength of the last hit, hits so far)
// 5: (travel speed now, riser build-up 0..1, openness after a riser 0..1, 0)
// 6..: one lamp per recent note: (world depth of the lamp, place on the
//      keyboard 0..1, seconds since the note, its strength)
const int S_TRAVEL = 0;
const int S_KICK = 1;
const int S_SNARE = 2;
const int S_HAT = 3;
const int S_NOTE = 4;
const int S_MOTION = 5;
const int S_LAMPS = 6;
const int LAMPS = 8;

// Travel speed (units per second) for a smoothed energy and a riser's
// build-up: loud passages rush, and a riser winds it up a little more (not
// so much that the honeycomb blurs away: a riser shows mostly as light).
float travelSpeed(float energy, float build) {
    return p_speed * (1.0 + 10.0 * energy * energy + 2.5 * build);
}

// Where a note sits on the keyboard (0 low .. 1 high): about 200 Hz to
// 1 kHz, where most melodies are, from its place on the spectrum axis. The
// range is narrow so that a melody's few notes spread round the tunnel.
float noteKey(float pitch) {
    return clamp((pitch - 0.33) / 0.25, 0.0, 1.0);
}
