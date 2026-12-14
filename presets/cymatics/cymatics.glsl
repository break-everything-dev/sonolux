// Cymatics: Chladni plate physics shared by all passes.
//
// A square plate (-1..1) with free edges, driven at its centre. Its standing
// waves are psi = cos(n pi x) cos(m pi y) + cos(m pi x) cos(n pi y) (only this
// symmetric combination couples to a central drive), with resonant frequency
// proportional to n^2 + m^2. The loudest tone picks the mode whose resonance
// lies closest to it; sand is thrown off the moving parts and settles on the
// nodal lines (psi = 0).

const int CYM_MODES = 17;
const ivec2 CYM_MODE[CYM_MODES] = ivec2[](
    ivec2(2, 1), ivec2(3, 1), ivec2(3, 2), ivec2(4, 1), ivec2(4, 2), ivec2(4, 3),
    ivec2(5, 1), ivec2(5, 2), ivec2(5, 3), ivec2(6, 1), ivec2(5, 4), ivec2(6, 3),
    ivec2(7, 2), ivec2(7, 4), ivec2(8, 3), ivec2(8, 5), ivec2(9, 4));

const float CYM_PLATE = 0.93;   // plate half-size in screen units (y -1..1)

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

// Current (morphing) plate shape from the plate state.
vec3 cymShape(vec2 p) {
    vec4 st = texelFetch(plate, ivec2(0, 0), 0);
    float w = smoothstep(0.0, 1.0, st.b);
    vec3 a = cymMode(int(st.g + 0.5), p);
    vec3 b = cymMode(int(st.r + 0.5), p);
    return mix(a, b, w);
}

// Vibration amplitude 0..~1.5 (smoothed drive from the plate state).
float cymDrive() {
    return texelFetch(plate, ivec2(1, 0), 0).b;
}
