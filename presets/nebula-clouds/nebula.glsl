// Nebula Clouds: shared camera and embedded stars.
//
// The camera drifts forward (+z) through an endless field of gas. Every
// NEB_CELL units along z there is one hidden star whose light makes the gas
// around it glow; stars are numbered so beats can light them in turn.

const float NEB_CELL = 4.5;

float nebTravel() {
    return uMusicTime * 0.55 * p_speed + uSeed * 40.0;
}

vec3 nebCamPos() {
    float z = nebTravel();
    return vec3(0.6 * sin(z * 0.11), 0.35 * sin(z * 0.083 + 1.0), z);
}

// Hidden star of cell c: position and base brightness.
vec4 nebStar(float c) {
    vec3 h = hash33(vec3(c, 17.0, 3.0));
    vec3 p = vec3((h.x * 2.0 - 1.0) * 1.6, (h.y * 2.0 - 1.0) * 1.0, (c + 0.3 + 0.4 * h.z) * NEB_CELL);
    return vec4(p, 0.45 + 0.8 * h.z);
}
