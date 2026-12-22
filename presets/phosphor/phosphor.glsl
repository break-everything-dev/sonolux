// Shared by the phosphor shaders: where the beam is at waveform sample i,
// and what the music does to the beam and the phosphor.
//
// The sound itself draws the trace (that is what a vector scope does); the
// music acts only through the beam and the screen:
// * kick: the scope's gain punches, so the trace swells outwards with a
//   flare, and a pale echo of the trace bursts outwards from it and fades,
//   like a shock wave of the punch;
// * snare: the beam splits into two traces that fly apart sideways and
//   slide back together, burning amber (the palette's middle turned half
//   way round the colour wheel), so a kick with a snare looks different
//   from a kick alone;
// * hi-hat: a few white glints along the trace;
// * note: the trace moves to its pitch's place on a diagonal like keys
//   (low notes lower left, high notes upper right), tilts with it, snaps
//   to the new note (like a scope's trigger) and burns in its pitch's
//   colour at the same brightness (low notes bluer, high notes greener);
//   the phosphor keeps each note's colour while it fades, so a melody
//   leaves bands of colour; each note flares the beam briefly, and the
//   beam parks for an instant on a dial round the scope at the note's
//   pitch (low left, over the top, high right), striking a bright mark
//   that leaves a short trail of fading dots;
// * riser (lasting noise): step by step the trace grows, spins and churns
//   faster and the beam trembles, the phosphor holds longer and glows
//   brighter into a disc of light,
//   the beam defocuses, the glow climbs the palette and the graticule
//   lights up; the drop's first kick wipes the screen and swells the
//   trace the most;
// * after a riser (the drop): a larger, brighter trace with longer, paler
//   trails for a while.

// State buffer `events` (8 x 1, written by events.frag): texels 0-3 kick,
// snare, hi-hat and note as (seconds since the last hit, the pulse last
// frame, strength of the last hit, hits so far); texel 4 the riser as
// (build-up 0..1, seconds since the drop, size of the drop, the trace's
// spin in radians); texel 5 the keyboard as (the beam's offset along the
// keyboard axis, eased; the latest note's place on it; seconds since that
// note; its strength). Notes below the keyboard (a bass line) count as
// hits but do not move or colour the beam: the bass already sizes it.
const int EV_KICK = 0;
const int EV_SNARE = 1;
const int EV_HAT = 2;
const int EV_NOTE = 3;
const int EV_RISER = 4;
const int EV_PITCH = 5;

// The trace is drawn in blocks of SEGMENTS instances (beam.vert): block 0
// the beam, block 1 its twin, which only shows while a snare splits the
// beam, block 2 the kick's echo; after them one instance, the key spot.
const int SEGMENTS = 1023;
const int BLOCK_TWIN = 1;
const int BLOCK_ECHO = 2;
const int BLOCKS = 3;

vec4 evGet(int i) {
    return texelFetch(events, ivec2(i, 0), 0);
}

// Envelope of the last hit of a tracker: full at the hit, easing out with
// time constant `tau` seconds.
float evEnv(vec4 tr, float tau) {
    return tr.b * exp(-tr.r / tau);
}

// A note's place on the keyboard axis, -1 (about 200 Hz) .. 1 (about
// 1 kHz), where most melodies sit. Notes below KEYBOARD_LOW (about
// 170 Hz) are a bass line.
const float KEYBOARD_LOW = 0.29;

float noteAxis(float pitch) {
    return clamp((pitch - 0.31) / 0.13 - 1.0, -1.0, 1.0);
}

float kickSwell() {
    return evEnv(evGet(EV_KICK), 0.14);
}

float snareSplit() {
    return evEnv(evGet(EV_SNARE), 0.16);
}

float hatGlint() {
    return evEnv(evGet(EV_HAT), 0.07);
}

// Envelope of the latest note on the keyboard.
float notePing() {
    vec4 k = evGet(EV_PITCH);
    return k.a * exp(-k.b / 0.12);
}

// A sharper envelope of the same note, for the beam's flare and the dial
// mark: mostly gone before the next note of a fast run (125 ms), so a run
// reads as a pulse.
float noteFlash() {
    vec4 k = evGet(EV_PITCH);
    return k.a * exp(-k.b / 0.05);
}

// The kick's echo: (how far it has burst out, 0 at the hit .. 1; its
// strength, fading within ~0.3 s).
vec2 kickEcho() {
    vec4 k = evGet(EV_KICK);
    return vec2(1.0 - exp(-k.r / 0.07), k.r < 0.4 ? k.b * exp(-k.r / 0.1) : 0.0);
}

// How much the latest note on the keyboard colours the beam: full at the
// note, fading within about a second, so a run of notes keeps it on.
float noteColour() {
    return exp(-evGet(EV_PITCH).b / 0.6);
}

// How far a riser has built up, 0..1, from the build-up: the part above
// the little that hiss and plucks leave in a quiet passage, eased so the
// first steps of a riser already show.
float windOf(float build) {
    return pow(clamp((build - 0.06) / 0.9, 0.0, 1.0), 0.75);
}

float riserWind() {
    return windOf(evGet(EV_RISER).r);
}

// The snare's colour: full at the hit, gone within ~0.25 s (sooner than
// the split itself), so the trace is back to its own colour after it.
float snareHeat() {
    return clamp(1.4 * evEnv(evGet(EV_SNARE), 0.09), 0.0, 1.0);
}

// 1 at the drop's first kick, gone within ~0.5 s.
float dropFresh() {
    vec4 r = evGet(EV_RISER);
    return r.b * exp(-r.g / 0.35);
}

// The drop's own look: 1 at the drop, fading over the next half minute.
float dropOpen() {
    vec4 r = evGet(EV_RISER);
    return r.b * exp(-r.g / 25.0);
}

// Pixel scale of the current target relative to the output (the phosphor
// screen is half size).
float pxScale() {
    return uResolution.y / max(uOutputResolution.y, 1.0);
}

// Below ~270 px (thumbnails, tiny widgets) the beam's pixel-sized spot
// would cover a large share of the scope: shrink its halo and light with
// the output instead.
float smallScale() {
    return clamp(min(uOutputResolution.x, uOutputResolution.y) / 270.0, 0.25, 1.0);
}

// Scope radius in pixels of the current target.
float scopeRadius() {
    return 0.45 * min(uResolution.x, uResolution.y) * p_size * (1.0 + 0.06 * uBass);
}

// How much bigger than the scope the music draws the trace: the kick's
// swell (biggest on the drop), a riser's build-up and the drop's look.
float traceScale() {
    float s = 1.0 + (0.38 + 0.3 * dropFresh()) * kickSwell() + 0.7 * riserWind() + 0.12 * dropOpen();
    return min(s, 1.9);
}

// Rotate a colour's hue by `turns`, keeping its brightness.
vec3 hueTurn(vec3 c, float turns) {
    const vec3 lumaW = vec3(0.2126, 0.7152, 0.0722);
    vec3 h = rgb2hsv(max(c, vec3(0.0)));
    vec3 t = hsv2rgb(vec3(fract(h.x + turns), h.y, h.z));
    return t * (dot(c, lumaW) / max(dot(t, lumaW), 1e-3));
}

// The hue turn of a note's colour: low notes towards blue, high notes
// towards green.
float noteTurn(float axis) {
    return -0.17 * axis;
}

// `c` moved towards `tint`'s hue, keeping its brightness.
vec3 tinted(vec3 c, vec3 tint) {
    const vec3 lumaW = vec3(0.2126, 0.7152, 0.0722);
    return tint * (dot(c, lumaW) / max(dot(tint, lumaW), 1e-3));
}

// The snare's colour at the brightness of `c`: the palette's middle turned
// about half way round the colour wheel (amber for the default teal).
vec3 snareColour(vec3 c) {
    return tinted(c, hueTurn(palette(0.6), -0.42));
}

#ifdef SONOLUX_VERTEX
// Beam position for sample i, relative to the scope's centre, in pixels.
// X = left, Y = right (delayed by `spread` samples), turned 45 degrees so
// a centred (mono) sound stands upright; with a delay, mono sounds open
// into loops and rosettes.
vec2 beamOffset(int i) {
    int a = clamp(i, 0, 1023);
    int b = clamp(i - p_spread, 0, 1023);
    float l = texelFetch(deflect, ivec2(a, 0), 0).r;
    float r = texelFetch(deflect, ivec2(b, 0), 0).g;
    float gain = 0.95 / max(texelFetch(level, ivec2(0), 0).r, 0.08);
    // A riser spins the trace (see events.frag), and the latest note tilts
    // it like a needle on a dial (low notes to the left, high notes to the
    // right), gliding with the beam's place.
    float tilt = -0.35 * evGet(EV_PITCH).r;
    vec2 v = rot(0.25 * PI + evGet(EV_RISER).a + tilt) * vec2(l, r) * gain;
    // Soft limit so the loudest peaks stay on the screen.
    v /= 1.0 + 0.6 * max(length(v) - 0.7, 0.0);
    return v * scopeRadius();
}

// Where the trace's centre sits: the latest note's place on a diagonal,
// like keys (low notes lower left, high notes upper right). As a riser
// builds, the beam trembles more and more (a new offset every frame).
vec2 beamCentre() {
    vec2 axis = normalize(vec2(1.0, 0.7));
    float w = riserWind();
    vec2 tremble = (hash22(vec2(uFrame, 17.0)) - 0.5) * 0.16 * w * w * scopeRadius();
    return 0.5 * uResolution + axis * evGet(EV_PITCH).r * 0.4 * scopeRadius() + tremble;
}
#endif

// Light per pixel of trace scales with 1 / segment length (a slow beam
// dwells longer). Measured against the scope's size so a bigger scope
// isn't dimmer.
float dwell(float len) {
    return scopeRadius() / 140.0 / max(len, 1.2 * pxScale());
}

// Energy the beam deposits per sample: brighter with louder music, gone at
// silence (so no dot burns into the middle of the screen). Each kick
// flares it by `flare`, a riser builds it up by `rise` (the phosphor much
// more than the live beam, so a riser glows steadily brighter instead of
// flickering), each note flares it by `note` (less when a kick lands
// with it: the kick already flares it) and the drop lifts it a little.
// The flares stay small: the kick's swell and the snare's split change
// the trace's shape, and brightness on top of that would flash.
float beamEnergy(float flare, float rise, float note) {
    float kick = kickSwell();
    float music = 1.0 + flare * kick + note * noteFlash() * (1.0 - 0.8 * min(kick, 1.0)) + rise * riserWind()
        + 0.15 * dropOpen();
    return 0.8 * p_brightness * smallScale() * (0.35 + 0.65 * uEnergy) * music * (1.0 - uSilence)
        * smoothstep(0.0, 0.06, uEnergy);
}
