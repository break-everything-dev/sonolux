// Field lines: shared field, particle indexing, camera and music state.
//
// Five magnetic dipoles, one per analyser band (bass .. treble), drift on
// slow Lissajous paths with slowly turning axes. Each particle belongs to one
// dipole and streams along its field lines (closed loops through the
// dipole), drifting round the axis, so every dipole wears a glowing,
// spinning cage of loops. The other dipoles deflect it a little. Bands set
// how big and fast each cage is. Everything lives in a unit-ish cube; the
// camera orbits it slowly.
//
// What the music does, all through the field and the particles:
// * kick: every cage puffs out from its pole (the bass pole's the most)
//   and is back on its loops within ~0.2 s; the bass pole flares;
// * snare: the upper poles' cages flip over (the lower ones rock a
//   little), back and forth at alternate snares, so a kick with a snare
//   turns the cages as well as puffing them;
// * hi-hat: a scatter of particles races along the loops and glints;
// * note: the pole for its pitch (low notes the bass pole, high notes the
//   treble pole) flares, and its loops race, swell and burn white;
// * riser: the swirl races faster and faster (the simulation clock speeds
//   up), the poles draw together, the cages tumble slowly and throw off
//   sparks, and the poles glow hotter, step by step, until the drop's
//   first kick blows the knot apart; after a riser the poles roam wider
//   and the colours run warmer.
//
// A cage's own move (a puff or a flip) draws longer streaks than its flow;
// they spread the same light over that length instead of adding more, so
// the hits keep the cages' colours.

const int MAG_POLES = 5;
const int MAG_SIDE = 256;   // state textures are MAG_SIDE x MAG_SIDE

// Music state (`music`, 32 x 1, written by music.frag). Texels 0-3 track
// the kick, snare, hi-hat and note as (seconds since the last hit, the
// pulse last frame, strength of the last hit, hits so far); texel 4
// follows a riser as (build-up 0..1, seconds since the drop, size of the
// drop, unused); texels 8-12 are one bell per pole, rung by a note of its
// pitch: (seconds since, unused, strength, pitch); texels 16-20 say how
// each pole's cage moves this frame: (puff scale, its ratio to last
// frame's, unused, tumble angle this frame); texels 24-28 hold how far
// snares and a riser have tumbled each pole's axis (r, radians, wrapped).
const int FL_KICK = 0;
const int FL_SNARE = 1;
const int FL_HAT = 2;
const int FL_NOTE = 3;
const int FL_RISER = 4;
const int FL_BELL = 8;
const int FL_POLE = 16;
const int FL_TUMBLE = 24;

vec4 magMusic(int i) {
    return texelFetch(music, ivec2(i, 0), 0);
}

// Envelope of the last hit: its strength, easing out with time constant
// `tau` seconds.
float magEnv(vec4 tr, float tau) {
    return tr.b * exp(-tr.r / tau);
}

// The pole a note of this pitch rings: low notes the bass pole, high notes
// the treble pole, about half an octave apart (~230 Hz .. 1 kHz).
int magNotePole(float pitch) {
    return clamp(int(floor((pitch - 0.32) / 0.048)), 0, MAG_POLES - 1);
}

// How far a riser has built up, 0..1: the build-up above the little that
// hiss and plucks leave in a quiet passage, eased so the first steps of a
// riser already show.
float magWind() {
    return pow(clamp((magMusic(FL_RISER).r - 0.06) / 0.9, 0.0, 1.0), 0.75);
}

// How open the field stays after a drop (the drop's size, fading over the
// next quarter minute), so the drop looks different from a groove that
// had no build-up.
float magOpen() {
    vec4 rs = magMusic(FL_RISER);
    return rs.b * exp(-rs.g / 14.0);
}

// The drop itself: its size on the frame the first kick lands, gone within
// a fraction of a second.
float magDrop(float tau) {
    vec4 rs = magMusic(FL_RISER);
    return rs.b * exp(-rs.g / tau);
}

// True on the frame the drop's first kick lands.
bool magDropNow() {
    vec4 rs = magMusic(FL_RISER);
    return rs.g == 0.0 && rs.b > 0.0 && uFrame > 0.5;
}

// The hi-hat glitter: a different tenth of the particles at each hat.
float magHatPick(int i, vec4 hat) {
    return hash12(vec2(float(i) * 0.37, hat.a + 0.5)) < 0.1 ? 1.0 : 0.0;
}

// A riser's sparks: a different few particles every frame, more of them
// as it builds.
float magSparkPick(int i, float wind) {
    return hash12(vec2(float(i) * 0.61, uFrame)) < 0.025 * wind ? 1.0 : 0.0;
}

// The line a snare flips and a riser tumbles a pole's cage round (fixed
// per pole).
vec3 magTumbleAxis(int k) {
    float a = float(k) * 2.1 + 0.5;
    return normalize(vec3(sin(a), 0.35, cos(a)));
}

// v turned by angle a round the unit axis m (Rodrigues).
vec3 magTurn(vec3 v, vec3 m, float a) {
    float c = cos(a);
    return v * c + cross(m, v) * sin(a) + m * dot(m, v) * (1.0 - c);
}

float magBand(int k) {
    if (k == 0) return uBass;
    if (k == 1) return uLowMid;
    if (k == 2) return uMid;
    if (k == 3) return uHighMid;
    return uTreble;
}

// How far the poles roam: a riser draws them together towards the middle;
// after a drop they roam wider.
float magSpread() {
    return mix(1.0, 0.72, magWind()) * (1.0 + 0.22 * magOpen());
}

// Pole position at music time T, for a given magSpread() (loops over the
// poles read it once).
vec3 magPoleAt(int k, float T, float spread) {
    float fk = float(k);
    // A little slower than the flow, so the hits, not the drift, carry
    // the music.
    vec3 w = vec3(0.21, 0.17, 0.13) * (1.0 + 0.23 * fk) * 0.75;
    vec3 ph = vec3(1.7, 4.1, 2.9) * (fk + 1.0) + uSeed * 6.0;
    vec3 p = vec3(sin(T * w.x + ph.x), sin(T * w.y + ph.y) * 0.75, sin(T * w.z + ph.z));
    return p * (0.5 + 0.07 * fk) * spread;
}

vec3 magPole(int k, float T) {
    return magPoleAt(k, T, magSpread());
}

// Spin axis of a pole (turns slowly so the swirl planes change), tumbled
// by snares and a riser (the position pass turns the particles with it).
vec3 magAxis(int k, float T) {
    float fk = float(k);
    float a = T * 0.11 * (1.0 + 0.3 * fk) + fk * 2.4;
    float b = T * 0.07 + fk * 1.3;
    vec3 m = normalize(vec3(cos(a) * sin(b + 1.0), cos(b + 1.0), sin(a) * sin(b + 1.0)));
    return magTurn(m, magTumbleAxis(k), magMusic(FL_TUMBLE + k).r);
}

// Pole strength: a quiet floor plus its band.
float magStrength(int k) {
    return (0.35 + 1.4 * magBand(k)) * mix(1.0, 0.5, uSilence);
}

// Field-line shell scale of a pole: band level and energy open the loops,
// the bass pulls every cage a little tighter (its strength goes up), a
// kick puffs every cage out and a note swells its pole's cage (the puff
// scale the position pass applies, so the field agrees with it), a riser
// draws every cage in.
float magShell(int k) {
    float b = magBand(k);
    return (1.15 + 0.6 * b + 0.5 * uEnergy) * (1.0 - 0.22 * uBass) * clamp(magMusic(FL_POLE + k).r, 0.5, 2.0)
        * mix(1.0, 0.9, magWind()) * (1.0 + 0.12 * magOpen());
}

ivec2 magTexel(int i) {
    return ivec2(i % MAG_SIDE, i / MAG_SIDE);
}

int magIndex(vec2 fragCoord) {
    ivec2 c = ivec2(fragCoord);
    return c.y * MAG_SIDE + c.x;
}

// Music-time step of this frame (from the clock buffer), scaled by speed.
float magStep() {
    vec4 c = texelFetch(clock, ivec2(0, 0), 0);
    return clamp(c.r, 0.0, 0.1) * p_speed;
}

float magTime() {
    return texelFetch(clock, ivec2(0, 0), 0).g;
}

// The camera's punch: each kick pushes it in a little, the drop more.
float magPunch() {
    return 1.0 + 0.035 * magEnv(magMusic(FL_KICK), 0.1) * p_burst + 0.08 * magDrop(0.4);
}

// Camera: slow orbit, gentle bob, zoomed by magPunch(). Returns (ndc.xy,
// depth).
vec3 magProjectAt(vec3 p, float T, float punch) {
    float yaw = T * 0.05 + uSeed * TAU;
    float pitch = 0.35 + 0.15 * sin(T * 0.045);
    p.xz = rot(yaw) * p.xz;
    p.yz = rot(pitch) * p.yz;
    float dist = 3.5;
    float depth = dist - p.z;
    float f = 3.0 * punch / max(depth, 0.2);
    vec2 s = p.xy * f;
    return vec3(s.x / uAspect, s.y, depth);
}

vec3 magProject(vec3 p, float T) {
    return magProjectAt(p, T, magPunch());
}
