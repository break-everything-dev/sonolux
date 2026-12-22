// Cymatics: Chladni plate physics shared by all passes.
//
// A square plate (-1..1) with free edges, driven at its centre. Its standing
// waves are psi = cos(n pi x) cos(m pi y) + cos(m pi x) cos(n pi y) (only this
// symmetric combination couples to a central drive), with resonant frequency
// proportional to n^2 + m^2. The loudest tone picks the mode whose
// resonance lies closest to it; sand is thrown off the moving parts and
// settles on the nodal lines (psi = 0). Drums strike the plate: the kick
// from the centre bolt (a ring wave runs out to the rim), the snare rattles
// it all at once. Each note taps it where its pitch sits.

const int CYM_MODES = 17;
const ivec2 CYM_MODE[CYM_MODES] = ivec2[](
    ivec2(2, 1), ivec2(3, 1), ivec2(3, 2), ivec2(4, 1), ivec2(4, 2), ivec2(4, 3),
    ivec2(5, 1), ivec2(5, 2), ivec2(5, 3), ivec2(6, 1), ivec2(5, 4), ivec2(6, 3),
    ivec2(7, 2), ivec2(7, 4), ivec2(8, 3), ivec2(8, 5), ivec2(9, 4));

// Plate state texels (written by plate.frag, see there).
const int CYM_KICK = 2;
const int CYM_SNARE = 3;
const int CYM_HAT = 4;
const int CYM_NOTE = 5;
const int CYM_SECTION = 6;
const int CYM_PREV_NOTE = 7;

// Plate half-size in screen units (y -1..1): a rectangular plate that fills
// the frame, whatever its aspect. The square-plate modes are stretched to
// it, which is close to what a real rectangular plate shows. (Uses the
// output's aspect: the simulation passes draw into small buffers.)
vec2 cymPlate() {
    float aspect = uOutputResolution.x / max(uOutputResolution.y, 1.0);
    return vec2(0.97 * max(aspect, 1.0), 0.94);
}

// Log-frequency (spectrum x) at which mode k resonates. The lowest mode is
// tuned near 120 Hz by default; `complexity` retunes the plate.
float cymModeX(int k) {
    ivec2 nm = CYM_MODE[k];
    float e = float(nm.x * nm.x + nm.y * nm.y);
    // ln(533) = 6.28: spectrum x spans 30 Hz .. 16 kHz logarithmically.
    return 0.3 - 0.16 * p_complexity + log(e / 5.0) / 6.28;
}

// Mode shape and gradient: (psi, dpsi/dx, dpsi/dy) at plate point p.
vec3 cymMode(int k, vec2 p) {
    ivec2 nm = CYM_MODE[clamp(k, 0, CYM_MODES - 1)];
    float n = float(nm.x) * PI;
    float m = float(nm.y) * PI;
    float cnx = cos(n * p.x), snx = sin(n * p.x);
    float cmx = cos(m * p.x), smx = sin(m * p.x);
    float cny = cos(n * p.y), sny = sin(n * p.y);
    float cmy = cos(m * p.y), smy = sin(m * p.y);
    float psi = cnx * cmy + cmx * cny;
    float dx = -n * snx * cmy - m * smx * cny;
    float dy = -m * cnx * smy - n * cmx * sny;
    return vec3(psi, dx, dy);
}

vec4 cymState(int texel) {
    return texelFetch(plate, ivec2(texel, 0), 0);
}

// Current (morphing) plate shape from the plate state.
vec3 cymShape(vec2 p) {
    vec4 st = cymState(0);
    float w = smoothstep(0.0, 1.0, st.b);
    vec3 a = cymMode(int(st.g + 0.5), p);
    vec3 b = cymMode(int(st.r + 0.5), p);
    return mix(a, b, w);
}

// Vibration amplitude 0..~1.5 (smoothed drive from the plate state).
float cymDrive() {
    return cymState(1).b;
}

// Slow musical intensity 0..1 (seconds-scale): quiet intros are sparse,
// dim and use low modes; drops are bright, busy and use high modes.
float cymIntensity() {
    return cymState(1).a;
}

// A hit's envelope: its strength, decaying over `tau` seconds since it.
float cymHit(int texel, float tau) {
    vec4 h = cymState(texel);
    return h.b * exp(-h.g / tau);
}

// How far a riser has built, 0..1 (cleared by the drop's first kick).
float cymRiser() {
    return cymState(CYM_SECTION).g;
}

// 1 just after a riser's drop, fading over a few tens of seconds.
float cymDrop() {
    return cymState(CYM_SECTION).b;
}

// A note's pitch (spectrum x) as 0 (low) .. 1 (high) over a melody's range.
float cymPitchT(float pitchX) {
    return clamp((pitchX - 0.33) / 0.22, 0.0, 1.0);
}

// A note's colour: deep for low keys, pale for high ones.
vec3 cymNoteColor(float pitchX) {
    return palette(0.42 + 0.55 * cymPitchT(pitchX));
}

// Where a note taps the plate, in screen units: low notes low on the left,
// high notes high on the right, like keys, so a run of notes walks across.
vec2 cymTapPoint(float pitchX) {
    float t = cymPitchT(pitchX);
    return vec2(mix(-0.8, 0.8, t), mix(-0.4, 0.4, t)) * cymPlate();
}

// One note's tap at screen point s (note state: g = seconds since, b =
// strength, a = pitch): its strength, decaying over `tau`, near its spot.
float cymTapAt(vec2 s, vec4 n, float tau) {
    vec2 d = s - cymTapPoint(n.a);
    return n.b * exp(-n.g / tau) * exp(-dot(d, d) / 0.07);
}

// The taps of the latest note and the one before it (which fades on its
// own rather than vanishing when the next note comes).
float cymTap(vec2 s, float tau) {
    return cymTapAt(s, cymState(CYM_NOTE), tau) + cymTapAt(s, cymState(CYM_PREV_NOTE), tau);
}

// The taps' colour weighted by their strength (divide by cymTap for the hue).
vec3 cymTapLight(vec2 s, float tau) {
    vec4 a = cymState(CYM_NOTE);
    vec4 b = cymState(CYM_PREV_NOTE);
    return cymNoteColor(a.a) * cymTapAt(s, a, tau) + cymNoteColor(b.a) * cymTapAt(s, b, tau);
}

// The kick's ring wave at screen point s (plate centre at 0): 0..~1 on its
// front, which runs from the centre bolt to the corners in about 0.3 s.
float cymKickFront(vec2 s) {
    vec4 k = cymState(CYM_KICK);
    float age = k.g;
    if (age > 0.45) {
        return 0.0;
    }
    float radius = 0.05 + age * 6.5;
    float width = 0.08 + 0.3 * age;
    float d = (length(s) - radius) / width;
    return k.b * exp(-d * d) * (1.0 - smoothstep(0.25, 0.45, age));
}

// Colour change at equal brightness (keeps the figure's light steady).
vec3 cymTinted(vec3 c, vec3 tint, float amount) {
    const vec3 lumaW = vec3(0.2126, 0.7152, 0.0722);
    return mix(c, tint * (dot(c, lumaW) / max(dot(tint, lumaW), 1e-3)), amount);
}
