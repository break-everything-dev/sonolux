// Orbits: shared orrery layout and camera.
//
// Planet k (0 = innermost) listens to one of eight log-frequency bands:
// the inner, small, quick planets hear the treble, the big outer ones the
// bass, like a solar system where the giants carry the weight.

const int ORB_N = 8;
const float ORB_CAM = 3.6;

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
    return texelFetch(sky, ivec2(k, 0), 0);
}
