// Galaxy model shared by all passes (density-wave construction).
//
// Every disk star moves on an ellipse centred on the core. The ellipses get
// flatter towards mid-radius and each one is turned a little further than the
// one inside it, so orbits crowd together along two spiral arms. Stars flow
// through the arms while the arm pattern itself turns slowly: no simulation,
// every position is a closed-form function of music time.

const float GAL_TWIST = 2.5;   // radians the ellipses turn from core to rim
const float GAL_CAM_DIST = 3.4;

// Turning angle of the whole arm pattern (clockwise, so the arms trail).
float galPattern() {
    return -0.045 * p_speed * uMusicTime + uSeed * TAU;
}

// Minor/major axis ratio of the orbit with semi-major axis a.
float galFlatten(float a) {
    return 1.0 - 0.34 * smoothstep(0.05, 0.3, a) * (1.0 - smoothstep(0.9, 1.5, a));
}

// Point on orbit a at orbital phase phi, in the galaxy plane.
vec2 galEllipse(float a, float phi) {
    float b = a * galFlatten(a);
    return rot(a * GAL_TWIST + galPattern()) * vec2(a * cos(phi), b * sin(phi));
}

// Orbital phase: a flat rotation curve with a solid-body core.
float galPhase(float a, float phi0) {
    float omega = 0.15 / max(a, 0.14);
    return phi0 - omega * p_speed * uMusicTime;
}

// How tightly neighbouring orbits crowd at this point (about 1 between the
// arms, 2..5 inside them). Spacing to the next orbit measured along the normal.
float galCrowd(float a, float phi) {
    const float da = 0.01;
    vec2 p0 = galEllipse(a, phi);
    vec2 p1 = galEllipse(a + da, phi);
    vec2 t = galEllipse(a, phi + 0.02) - p0;
    float tl = length(t);
    vec2 n = tl > 1e-6 ? vec2(-t.y, t.x) / tl : vec2(1.0, 0.0);
    return da / max(abs(dot(p1 - p0, n)), da * 0.08);
}

// Camera: galaxy plane tilted away from the viewer, mild perspective.
float galTilt() {
    return radians(clamp(p_tilt, 0.0, 85.0)) + 0.035 * sin(uTime * 0.043);
}

float galZoom() {
    return 2.45 * (1.0 + 0.035 * uBass);
}

// Core flare: eased swell after each beat (~0.4 s), scaled by its strength.
float galFlare() {
    vec4 st = texelFetch(state, ivec2(0, 0), 0);
    return st.b * smoothstep(0.0, 0.12, st.r) * exp(-st.r / 0.4);
}

// Galaxy space -> (screen x, screen y, depth). Screen units: y in -1..1.
vec3 galProject(vec3 p) {
    float yaw = 0.025 * sin(uTime * 0.031);
    p.xy = rot(yaw) * p.xy;
    float ti = galTilt();
    float c = cos(ti);
    float s = sin(ti);
    vec3 v = vec3(p.x, p.y * c - p.z * s, p.y * s + p.z * c);
    float depth = GAL_CAM_DIST + v.z;
    float f = GAL_CAM_DIST * galZoom() / max(depth, 0.1);
    return vec3(v.xy * f, depth);
}

// Screen point -> galaxy-plane coordinates (inverse of galProject at z = 0).
vec2 galPlane(vec2 s) {
    float ti = galTilt();
    float c = cos(ti);
    float sn = sin(ti);
    // View ray through s: v.xy = s * depth / (D * zoom), depth = D + v.z.
    // On the plane, v = (x, y c, y s) for plane point (x, y).
    float k = 1.0 / (GAL_CAM_DIST * galZoom());
    // y c = s.y k (D + y sn)  =>  y = s.y k D / (c - s.y k sn)
    float den = c - s.y * k * sn;
    float y = s.y * k * GAL_CAM_DIST / (abs(den) > 1e-4 ? den : 1e-4);
    float depth = GAL_CAM_DIST + y * sn;
    float x = s.x * k * depth;
    float yaw = 0.025 * sin(uTime * 0.031);
    return rot(-yaw) * vec2(x, y);
}

// Standard normal sample from two uniforms.
float galGauss(float u1, float u2) {
    return sqrt(-2.0 * log(max(u1, 1e-6))) * cos(TAU * u2);
}

// Uniform hashes for instance id and a salt.
float galHash(int id, float salt) {
    return hash12(vec2(float(id), salt));
}

// Resolution scale for point sizes (sizes are designed at 540 px height).
float galPx() {
    return uResolution.y / 540.0;
}

// Density-wave pulse: each beat sends a soft ring of light out through the
// disk. `r` is the orbit radius; reads the beat tracker buffer.
float galRing(float r) {
    vec4 st = texelFetch(state, ivec2(0, 0), 0);
    float t = st.r;
    float R = 0.1 + 1.1 * t;
    float w = 0.05 + 0.08 * t;
    float x = (r - R) / w;
    return st.b * exp(-x * x) * exp(-2.4 * t) * smoothstep(0.0, 0.04, t) * smoothstep(0.03, 0.15, r);
}
