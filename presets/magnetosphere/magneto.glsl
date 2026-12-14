// Magnetosphere: shared field, particle indexing and camera.
//
// Five magnetic dipoles, one per analyser band (bass .. treble), drift on
// slow Lissajous paths with slowly turning axes. Each particle belongs to one
// dipole and streams along its field lines (closed loops through the
// dipole), drifting round the axis, so every dipole wears a glowing,
// spinning cage of loops. The other dipoles deflect it a little. Bands set
// how big and fast each cage is; beats inflate the loops. Everything lives in
// a unit-ish cube; the camera orbits it slowly.

const int MAG_POLES = 5;
const int MAG_SIDE = 256;   // state textures are MAG_SIDE x MAG_SIDE

float magBand(int k) {
    if (k == 0) return uBass;
    if (k == 1) return uLowMid;
    if (k == 2) return uMid;
    if (k == 3) return uHighMid;
    return uTreble;
}

// Pole position at music time T.
vec3 magPole(int k, float T) {
    float fk = float(k);
    vec3 w = vec3(0.21, 0.17, 0.13) * (1.0 + 0.23 * fk);
    vec3 ph = vec3(1.7, 4.1, 2.9) * (fk + 1.0) + uSeed * 6.0;
    vec3 p = vec3(sin(T * w.x + ph.x), sin(T * w.y + ph.y) * 0.75, sin(T * w.z + ph.z));
    return p * (0.55 + 0.08 * fk);
}

// Spin axis of a pole (turns slowly so the swirl planes change).
vec3 magAxis(int k, float T) {
    float fk = float(k);
    float a = T * 0.11 * (1.0 + 0.3 * fk) + fk * 2.4;
    float b = T * 0.07 + fk * 1.3;
    return normalize(vec3(cos(a) * sin(b + 1.0), cos(b + 1.0), sin(a) * sin(b + 1.0)));
}

// Pole strength: a quiet floor plus its band.
float magStrength(int k) {
    return (0.35 + 1.4 * magBand(k)) * mix(1.0, 0.5, uSilence);
}

// Field-line shell scale of a pole: bass and band level make it bigger,
// beats inflate it briefly.
float magShell(int k) {
    float b = magBand(k);
    return (0.7 + 0.5 * b + 0.45 * uEnergy + (k == 0 ? 0.3 * uBass : 0.0)) * (1.0 + 0.5 * uBeat * uBeat * p_burst);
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

// Camera: slow orbit, gentle bob. Returns (ndc.xy, depth).
vec3 magProject(vec3 p, float T) {
    float yaw = T * 0.06 + uSeed * TAU;
    float pitch = 0.35 + 0.15 * sin(T * 0.045);
    p.xz = rot(yaw) * p.xz;
    p.yz = rot(pitch) * p.yz;
    float dist = 3.1;
    float depth = dist - p.z;
    float f = 3.0 / max(depth, 0.2);
    vec2 s = p.xy * f;
    return vec3(s.x / uAspect, s.y, depth);
}
