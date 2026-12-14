// Ferrofluid: a heightfield pool (flat-topped dome) with Rosensweig-style
// spikes on a slowly turning hexagonal lattice. Each spike's height comes
// from the spectrum at its distance from the centre (bass in the middle,
// treble at the rim). The heightfield is marched with conservative steps and
// refined by bisection, then shaded as a black mirror reflecting a dark
// studio with warm softboxes and coloured strips.

const int STEPS = 96;
const float R0 = 1.0;        // pool radius
const float HMAX = 0.75;     // highest possible surface point
const float DOME = 0.085;    // pool thickness at the centre

float gAlive;
float gBeat;
float gBass;
float gRot;

// Flat-topped pool profile (0 outside).
float pool(vec2 xz, out float rim) {
    float a = atan(xz.y, xz.x);
    // The mids make the rim wobble.
    float rr = R0 * (1.0 + 0.035 * sin(3.0 * a + uMusicTime * 0.7) * (0.3 + uMid * gAlive)
                         + 0.02 * sin(5.0 * a - uMusicTime * 0.5));
    float r = length(xz) / rr;
    rim = r;
    float x = clamp(1.0 - r * r * r * r, 0.0, 1.0);
    return DOME * sqrt(x);
}

// Spike field at xz: height added on top of the pool.
float spikeField(vec2 xz, float rim) {
    if (rim > 0.97) {
        return 0.0;
    }
    float s = 0.2 / p_density;                       // lattice spacing
    vec2 q = rot(gRot) * xz / s;
    const vec2 HS = vec2(1.0, 1.7320508);
    vec2 ha = mod(q, HS) - 0.5 * HS;
    vec2 hb = mod(q - 0.5 * HS, HS) - 0.5 * HS;
    vec2 g = dot(ha, ha) < dot(hb, hb) ? ha : hb;    // offset from the nearest centre
    vec2 c = (q - g) * s;                             // centre (lattice frame)
    float rc = length(c) / R0;
    // Spikes only well inside the pool; the rim stays smooth.
    float mask = smoothstep(0.9, 0.6, rc);
    if (mask <= 0.0) {
        return 0.0;
    }
    float level = spectrum(0.02 + 0.85 * clamp(rc / 0.85, 0.0, 1.0));
    float h = mask * gAlive * p_spikes * (0.015 + 0.05 * uEnergy + 0.48 * smoothstep(0.08, 0.75, level) * (0.55 + 0.45 * gBass)
                                         + 0.07 * gBeat);
    // Beats also send a ring outwards that lifts the spikes it passes.
    float ring = exp(-pow((rc - (1.0 - gBeat) * 0.9) / 0.12, 2.0)) * gBeat;
    h += ring * 0.08 * mask * gAlive;
    // Concave cone with a softened tip (lattice units).
    float d = length(g) * s;
    float rad = 0.5 * s;
    float k = clamp(1.0 - sqrt(d * d + 0.00006) / rad, 0.0, 1.0);
    return h * k * k;
}

float height(vec2 xz) {
    float rim;
    float p = pool(xz, rim);
    if (p <= 0.0) {
        return 0.0;
    }
    return p + spikeField(xz, rim);
}

// Dark studio seen in direction d (what the fluid reflects), in a frame
// that follows the camera (+z = the way the camera looks), so the lighting
// stays composed while the camera circles: a warm backlight behind the pool
// outlines the spikes, coloured strips on both sides, a soft key above.
vec3 studio(vec3 d) {
    float az = atan(d.x, d.z);
    float el = d.y;
    vec3 c = vec3(0.01) + palette(0.15) * 0.04 * smoothstep(-0.1, 0.6, el);
    float pulse = 1.0 + 0.6 * gBeat;
    // Backlight: a wide warm band low behind the pool.
    float back = exp(-pow(az / 0.55, 2.0)) * smoothstep(-0.05, 0.08, el) * smoothstep(0.45, 0.15, el);
    c += palette(0.66) * back * 3.0 * pulse;
    // A faint warm ceiling bounce ahead, so the flat pool reads as a mirror.
    c += palette(0.7) * 0.22 * smoothstep(0.1, 0.55, el) * exp(-az * az / 1.2);
    // Side strips.
    float s1 = exp(-pow((az - 1.45) / 0.16, 2.0)) * smoothstep(-0.05, 0.1, el) * smoothstep(0.75, 0.45, el);
    float s2 = exp(-pow((az + 1.5) / 0.16, 2.0)) * smoothstep(-0.05, 0.1, el) * smoothstep(0.75, 0.45, el);
    c += palette(0.45) * s1 * 2.0 * (0.8 + 0.6 * gBass);
    c += palette(0.82) * s2 * 1.6;
    // Soft key above, a little behind the camera.
    float kd = length(vec2(az > 0.0 ? az - PI : az + PI, (el - 0.75) * 2.0));
    // (A fixed cool white: the steel-blue highlight is part of the look.)
    c += vec3(0.85, 0.92, 1.0) * exp(-kd * kd / 0.12) * 2.6;
    // Treble: small point lights that sparkle on the spike tips.
    for (int i = 0; i < 4; i++) {
        float fi = float(i);
        vec3 ld = normalize(vec3(sin(fi * 2.4 + 0.5), 0.3 + 0.3 * hash11(fi), cos(fi * 2.4 + 0.5)));
        float sp = pow(max(dot(d, ld), 0.0), 700.0);
        c += palette(0.95) * sp * (0.5 + 6.0 * uTreble * gAlive);
    }
    return c;
}

// Floor: a dark plate in a warm spotlight pool.
vec3 floorColor(vec2 xz) {
    float r = length(xz - vec2(0.1, 0.05));
    float spot = exp(-r * r * 0.4);
    vec3 c = palette(0.12) * 0.1 + palette(0.62) * 0.55 * spot * (0.8 + 0.3 * gBass + 0.15 * gBeat);
    // Soft shadow/ink stain around the pool.
    float rim;
    pool(xz * 0.93, rim);
    c *= mix(0.6, 1.0, smoothstep(0.95, 1.2, rim));
    return c;
}

// Far background: darkness with a warm haze along the horizon.
vec3 background(vec3 rd) {
    return palette(0.1) * 0.03 + palette(0.58) * 0.1 * exp(-max(rd.y, 0.0) * 9.0) * (0.8 + 0.4 * gBass);
}

void main() {
    vec2 p = centered(vUv);
    gAlive = 1.0 - uSilence;
    gBeat = uBeat * uBeat * gAlive;
    gBass = uBass * gAlive;
    gRot = uMusicTime * 0.04;

    // Camera orbiting slowly, looking down at the pool.
    float ca = uMusicTime * 0.05 * p_speed + 0.6;
    vec3 ro = vec3(1.95 * sin(ca), 0.95, 1.95 * cos(ca));
    vec3 ta = vec3(0.0, 0.12, 0.0);
    vec3 fw = normalize(ta - ro);
    vec3 rt = normalize(cross(fw, vec3(0.0, 1.0, 0.0)));
    vec3 up = cross(rt, fw);
    vec3 rd = normalize(fw * 1.9 + rt * p.x + up * p.y);
    // World -> camera-aligned frame (rotation about y) for the studio lights.
    vec3 fh = normalize(vec3(fw.x, 0.0, fw.z));
    mat3 toCam = transpose(mat3(vec3(fh.z, 0.0, -fh.x), vec3(0.0, 1.0, 0.0), fh));

    vec3 col;
    // Rays that miss the floor look into the dark.
    if (rd.y >= -0.01) {
        col = background(rd);
        fragColor = vec4(col, 1.0);
        return;
    }
    float tFloor = -ro.y / rd.y;
    // Entry into the slab under HMAX, limited to the pool's bounding cylinder.
    float t0 = (HMAX - ro.y) / rd.y;
    vec2 oc = ro.xz;
    vec2 dc = rd.xz;
    float a = dot(dc, dc);
    float b = dot(oc, dc);
    float cc = dot(oc, oc) - 1.12 * 1.12;
    float disc = b * b - a * cc;
    bool hit = false;
    float t = tFloor;
    if (disc > 0.0) {
        float sq = sqrt(disc);
        float tc0 = (-b - sq) / a;
        float tc1 = (-b + sq) / a;
        float ts = max(t0, tc0);
        float te = min(tFloor, tc1);
        if (te > ts) {
            float tt = ts;
            float tPrev = ts;
            for (int i = 0; i < STEPS; i++) {
                vec3 pos = ro + rd * tt;
                float gap = pos.y - height(pos.xz);
                if (gap < 0.0) {
                    hit = true;
                    break;
                }
                tPrev = tt;
                tt += max(gap * 0.22, 0.005);
                if (tt > te) {
                    break;
                }
            }
            if (hit) {
                float lo = tPrev;
                float hi = tt;
                for (int k = 0; k < 6; k++) {
                    float m = 0.5 * (lo + hi);
                    vec3 pm = ro + rd * m;
                    if (pm.y < height(pm.xz)) {
                        hi = m;
                    } else {
                        lo = m;
                    }
                }
                t = 0.5 * (lo + hi);
            }
        }
    }

    vec3 pos = ro + rd * t;
    float rim;
    float ph = pool(pos.xz, rim);
    if (hit && ph > 0.0005) {
        // Fluid: normal from the heightfield.
        float e = 0.004;
        float hx = height(pos.xz + vec2(e, 0.0)) - height(pos.xz - vec2(e, 0.0));
        float hz = height(pos.xz + vec2(0.0, e)) - height(pos.xz - vec2(0.0, e));
        vec3 n = normalize(vec3(-hx, 2.0 * e, -hz));
        vec3 r = reflect(rd, n);
        float ndv = clamp(dot(n, -rd), 0.0, 1.0);
        float fres = 0.3 + 0.7 * pow(1.0 - ndv, 5.0);
        // Valleys between spikes see less of the studio.
        float lift = clamp((pos.y - ph) / 0.08, 0.0, 1.0);
        float occ = mix(0.45, 1.0, clamp(r.y * 1.5 + 0.3, 0.0, 1.0)) * mix(0.75, 1.0, lift);
        vec3 env = studio(toCam * r);
        // Reflections pointing down see the lit floor.
        if (r.y < 0.0) {
            env = mix(env, floorColor(pos.xz + r.xz * (pos.y / max(-r.y, 0.05))), smoothstep(0.0, -0.15, r.y));
        }
        col = palette(0.1) * 0.015 + env * fres * occ;
    } else {
        col = floorColor(pos.xz);
        // Distance falloff into the background haze.
        col = mix(background(rd), col, exp(-max(length(pos.xz) - 1.5, 0.0) * 0.45));
    }
    col *= mix(1.0, 0.8, uSilence);
    fragColor = vec4(col, 1.0);
}
