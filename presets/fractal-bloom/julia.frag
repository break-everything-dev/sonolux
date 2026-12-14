// Fractal Bloom: smooth-coloured Julia set with distance-estimated edges.
//
// Exterior: continuous escape time (n + 1 - log2(log|z|)) through a mirrored
// palette, so bands are seamless. Where bands get denser than a pixel, or
// the distance estimate says the set is thinner than a pixel, the colour
// fades to a local average instead of aliasing, so filaments never shimmer.
// Interior: dark, softly tinted by an orbit trap.

vec2 cmul(vec2 a, vec2 b) {
    return vec2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

// Mirrored palette lookup: continuous for any t.
vec3 pal(float t) {
    return palette(abs(fract(t) * 2.0 - 1.0));
}

void main() {
    vec4 st = texelFetch(seed, ivec2(0, 0), 0);
    float a = st.r * TAU;
    vec2 e1 = vec2(cos(a), sin(a));
    vec2 c = st.g * (0.5 * e1 - 0.25 * cmul(e1, e1));

    float scale = 1.5 / st.b;
    vec2 z = rot(st.a) * centered() * scale;
    float ps = 2.0 / uResolution.y * scale;      // pixel size in the complex plane

    int maxIt = clamp(p_detail, 16, 512);
    vec2 dz = vec2(1.0, 0.0);
    float m2 = dot(z, z);
    float trap = 1e9;
    int n = 0;
    bool escaped = false;
    for (int i = 0; i < 512; i++) {
        if (i >= maxIt) {
            break;
        }
        dz = 2.0 * cmul(z, dz);
        z = cmul(z, z) + c;
        m2 = dot(z, z);
        trap = min(trap, abs(m2 - 0.25));
        n = i;
        if (m2 > 1024.0) {
            escaped = true;
            break;
        }
    }

    float nu;
    float dist;
    if (escaped) {
        float lz = 0.5 * log(m2);
        nu = float(n) + 1.0 - log2(max(lz, 1e-6));
        dist = 0.5 * sqrt(m2) * lz / max(length(dz), 1e-12);
    } else {
        nu = float(maxIt);
        dist = 0.0;
    }

    float alive = mix(1.0, 0.55, uSilence);
    float drift = uTime * 0.01 + 0.15 * uMid;
    float freq = 0.045 * p_bands;
    float tcol = log(1.0 + max(nu, 0.0)) * 0.9 * p_bands + drift;
    // Band density on screen: fade towards an average where it aliases.
    float busy = clamp(fwidth(tcol) * 1.5, 0.0, 1.0);

    vec3 col;
    vec3 avg = palette(0.55);
    vec3 ext = mix(pal(tcol), avg, busy);
    // Brightness: dark far away, rising towards the set.
    float lift = smoothstep(0.0, 10.0, nu);
    ext *= 0.04 + lift * sqrt(lift);

    // Edge light from the distance estimate (pixel-relative, so it is a
    // crisp line at any zoom), brighter with treble, warmer with the bass.
    float edge = exp(-dist / (ps * (1.6 + 1.2 * uTreble)));
    vec3 edgeCol = mix(palette(0.8), vec3(1.0), 0.35);
    ext += edgeCol * edge * (0.35 + 0.5 * uTreble + 0.25 * uBass);

    // Interior: deep tint with orbit-trap rings, gently pulsing with energy.
    float petal = smoothstep(0.0, 0.5, sqrt(trap));
    vec3 inner = palette(0.0) * 0.35
               + pal(0.15 + petal * 0.5 + drift) * (0.03 + 0.16 * (1.0 - petal)) * (0.6 + 0.7 * uEnergy);

    // Coverage of the set within this pixel (distance estimate, ~1px ramp).
    float cover = escaped ? 1.0 - smoothstep(0.0, ps * 1.2, dist) : 1.0;
    // Pixels of the set's edge take the edge light instead of flat interior.
    vec3 setCol = escaped ? edgeCol * (0.5 + 0.4 * uTreble) : inner;
    col = mix(ext, setCol, cover);

    col *= alive;
    fragColor = vec4(col, 1.0);
}
