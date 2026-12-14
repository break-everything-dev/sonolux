// Nebula Clouds: shared camera and embedded stars.
//
// The camera drifts forward (+z) through an endless field of gas. Every
// NEB_CELL units along z there is one embedded star whose light makes the gas
// around it glow; stars are numbered so beats can light them in turn.

const float NEB_CELL = 4.5;

float nebTravel() {
    return uMusicTime * 0.5 * p_speed + uSeed * 40.0;
}

// Camera path (x, y) at depth z.
vec2 nebPath(float z) {
    return vec2(0.6 * sin(z * 0.11), 0.35 * sin(z * 0.083 + 1.0));
}

vec3 nebCamPos() {
    float z = nebTravel();
    return vec3(nebPath(z), z);
}

// Gentle yaw (x) and pitch (y) of the camera.
vec2 nebCamAngles() {
    float z = nebTravel();
    return vec2(0.16 * sin(z * 0.05), 0.09 * sin(z * 0.037 + 2.0));
}

// View ray for screen point s (centred, y up, aspect-corrected).
vec3 nebRayDir(vec2 s) {
    vec2 a = nebCamAngles();
    vec3 rd = normalize(vec3(s * 0.75, 1.0));
    rd.yz = rot(a.y) * rd.yz;
    rd.xz = rot(a.x) * rd.xz;
    return rd;
}

// Embedded star of cell c: position and base brightness. Stars sit off the
// flight path, so the camera passes them instead of flying into their glow.
vec4 nebStar(float c) {
    vec3 h = hash33(vec3(c, 17.0, 3.0));
    float z = (c + 0.3 + 0.4 * h.z) * NEB_CELL;
    float side = h.x < 0.5 ? -1.0 : 1.0;
    vec2 off = vec2(side * (1.2 + 2.0 * fract(h.x * 2.0)), (h.y * 2.0 - 1.0) * 1.1);
    return vec4(vec3(nebPath(z) + off, z), 0.5 + 0.7 * h.z);
}

// Beat light-up envelope of the star in cell c (four slots, in turn).
float nebFlash(vec4 env, float c) {
    int slot = int(mod(c, 4.0));
    return slot == 0 ? env.x : (slot == 1 ? env.y : (slot == 2 ? env.z : env.w));
}

vec4 nebEnvelopes() {
    return vec4(texelFetch(lights, ivec2(0, 0), 0).r, texelFetch(lights, ivec2(1, 0), 0).r,
                texelFetch(lights, ivec2(2, 0), 0).r, texelFetch(lights, ivec2(3, 0), 0).r);
}
