// Orbits: shared orrery layout, camera and state.
//
// Planet k (0 = innermost) listens to one of eight log-frequency bands:
// the inner, small, quick planets hear the treble, the big outer ones the
// bass, like a solar system where the giants carry the weight.
//
// What the music does, so that it can be seen: the kick punches the sun
// and sends a gravity wave out across the plane that pushes each orbit
// outwards as it passes; the snare whips the planets forward so their
// trails flare long; hi-hats glint on the small inner planets; each note
// rings the planet for its pitch like a bell (low notes the outer giants,
// high notes the inner planets); a riser winds the orrery up (orbits draw
// in, planets race, trails lengthen) and the drop's first kick releases it
// wider for the drop.

const int ORB_N = 8;
const float ORB_CAM = 3.6;

// State buffer `sky` (8 x 3):
// row 0, one texel per planet: (orbital angle, music time last frame,
//   smoothed band level, angular speed for the trail length);
// row 1, one texel per planet: (seconds since its note, the note's
//   strength, seconds since its hi-hat glint, the glint's strength);
// row 2, trackers: texels 0-3 kick, snare, hi-hat, note as (seconds since
//   the last hit, the pulse last frame, strength of the last hit, hits so
//   far); texel 4 the riser as (build-up 0..1, seconds since the drop,
//   size of the drop, unused).
const int ROW_PLANET = 0;
const int ROW_BELL = 1;
const int ROW_TRACK = 2;
const int T_KICK = 0;
const int T_SNARE = 1;
const int T_HAT = 2;
const int T_NOTE = 3;
const int T_RISER = 4;
// Hi-hats glint on the innermost (treble) planets, one after another.
const int HAT_PLANETS = 4;

float orbRadius(int k) {
    return 0.24 + 0.76 * pow(float(k) / float(ORB_N - 1), 0.9);
}

// Band of planet k: outermost = bass.
float orbLevel(int k) {
    float j = float(ORB_N - 1 - k);
    float x0 = 0.02 + 0.9 * j / float(ORB_N);
    float x1 = 0.02 + 0.9 * (j + 1.0) / float(ORB_N);
    return clamp(band(x0, x1) * 1.15, 0.0, 1.0);
}

// Planet radius in screen units (y -1..1).
float orbSize(int k, float level) {
    float base = mix(0.0165, 0.051, pow(float(k) / float(ORB_N - 1), 1.3));
    if (k == 5) {
        base *= 1.3;   // the "giant"
    }
    return base * (0.85 + 0.35 * level);
}

// The planet a note rings, by pitch like keys on a keyboard: about 200 Hz
// to 1.5 kHz (where most melodies sit) in eight steps of about four
// semitones, the lowest on the outermost planet and the highest on the
// innermost, so a rising run steps in towards the sun.
int orbNotePlanet(float pitch) {
    float slot = clamp(floor((pitch - 0.325) / 0.036), 0.0, float(ORB_N - 1));
    return ORB_N - 1 - int(slot);
}

float orbTilt() {
    return radians(clamp(p_tilt, 0.0, 85.0));
}

// Palette coordinate of planet k: each band its own shade, spread over the
// bright two thirds of the palette (treble planets palest).
float orbHue(int k) {
    return 0.42 + 0.56 * fract(float(ORB_N - 1 - k) * 0.381966 + 0.05);
}

float orbZoom() {
    return 1.55;
}

// Orbital plane -> view space (x right, y up, z = depth away from camera).
vec3 orbView(vec3 p) {
    float t = orbTilt();
    float c = cos(t);
    float s = sin(t);
    return vec3(p.x, p.y * c - p.z * s, ORB_CAM + p.y * s + p.z * c);
}

vec2 orbScreen(vec3 v) {
    return v.xy * (ORB_CAM * orbZoom() / max(v.z, 0.1));
}

// Screen point -> orbital-plane coordinates.
vec2 orbPlane(vec2 sc) {
    float t = orbTilt();
    float c = cos(t);
    float s = sin(t);
    float k = 1.0 / (ORB_CAM * orbZoom());
    float den = c - sc.y * k * s;
    float y = sc.y * k * ORB_CAM / (abs(den) > 1e-4 ? den : 1e-4);
    float depth = ORB_CAM + y * s;
    return vec2(sc.x * k * depth, y);
}

vec4 orbState(int k) {
    return texelFetch(sky, ivec2(k, ROW_PLANET), 0);
}

vec4 orbBell(int k) {
    return texelFetch(sky, ivec2(k, ROW_BELL), 0);
}

vec4 orbTrack(int i) {
    return texelFetch(sky, ivec2(i, ROW_TRACK), 0);
}

// Envelope of the last hit of a tracker: full at the hit, easing out with
// time constant `tau` seconds.
float orbEnv(vec4 tr, float tau) {
    return tr.b * exp(-tr.r / tau);
}

// How far a riser has wound the orrery up, 0..1: the build-up above the
// little that hiss and plucks leave in a quiet passage, eased so the first
// steps of a riser already show.
float orbWind(vec4 riser) {
    return pow(clamp((riser.r - 0.06) / 0.9, 0.0, 1.0), 0.75);
}

// How open the orrery stays after a drop (1 at the drop, fading over the
// next quarter minute), so the drop looks wider than a groove that had no
// build-up.
float orbOpen(vec4 riser) {
    return riser.b * exp(-riser.g / 14.0);
}
