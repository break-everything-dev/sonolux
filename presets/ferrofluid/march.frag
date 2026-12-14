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
float gSwell;
float gBass;
float gEnergy;     // slow (env pass)
float gSlowBass;   // slow (env pass)
float gRot;

// Eased beat swell: 0 on the beat frame, peaks ~90 ms later, gone by 250 ms
// (uBeat = (1 - age / 0.25 s)^2).
float beatSwell() {
    if (uBeat <= 0.0) {
        return 0.0;
    }
    float a = 1.0 - sqrt(clamp(uBeat, 0.0, 1.0));
    return sin(PI * a) * (1.0 - a) * 1.55;
}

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
                                         + 0.07 * gSwell);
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

// Studio seen in direction d (what the fluid reflects), in a frame that
// follows the camera (+z = the way the camera looks), so the lighting stays
// composed while the camera circles. A large softbox overhead (palette top)
// gives the flat pool and the spike flanks their big glossy highlights, a
// warm rim light low behind the pool outlines the spikes, coloured strips
// sit on both sides, and a cool key comes from above the camera.
vec3 studio(vec3 d) {
    float az = atan(d.x, d.z);
    float el = d.y;
    float energy = gEnergy;
    // Dim backdrop: a warm gradient near the horizon fading to black.
    vec3 c = palette(0.15) * 0.5 * smoothstep(0.7, 0.0, el) + vec3(0.006);
    c += mix(palette(0.6), palette(0.8), 0.5 * energy) * (0.16 + 0.62 * energy) * smoothstep(0.25, 0.0, el) * step(abs(az), 2.2);
    float pulse = 1.0 + 0.35 * gSwell;
    // Softbox overhead, slightly ahead: a soft, round-cornered light whose
    // reflection is a smooth glossy gradient across the black fluid.
    vec3 soft = mix(palette(0.86), vec3(1.0), 0.15);
    float sb = exp(-pow(az / 0.45, 4.0) - pow((el - 0.42) / 0.17, 4.0));
    c += soft * sb * (1.5 + 2.0 * energy) * pulse;
    // A long thin strip light lower down (a bright line across the pool).
    float strip = exp(-pow((el - 0.2) / 0.014, 2.0)) * smoothstep(1.3, 1.0, abs(az));
    c += soft * strip * (1.2 + 1.5 * energy) * pulse;
    // Rim light: a warm band low behind the pool.
    float back = exp(-pow(az / 0.6, 2.0)) * smoothstep(-0.05, 0.06, el) * smoothstep(0.24, 0.08, el);
    c += palette(0.72) * back * (2.0 + 2.0 * gSlowBass) * pulse;
    // Side strips.
    float s1 = exp(-pow((az - 1.45) / 0.16, 2.0)) * smoothstep(-0.05, 0.1, el) * smoothstep(0.75, 0.45, el);
    float s2 = exp(-pow((az + 1.5) / 0.16, 2.0)) * smoothstep(-0.05, 0.1, el) * smoothstep(0.75, 0.45, el);
    c += palette(0.6) * s1 * 2.4 * (0.7 + 0.8 * gSlowBass);
    c += palette(0.82) * s2 * 2.0 * (0.7 + 0.6 * energy);
    // Soft key above, a little behind the camera.
    float kd = length(vec2(az > 0.0 ? az - PI : az + PI, (el - 0.75) * 2.0));
    // (A fixed cool white: the steel-blue highlight is part of the look.)
    c += vec3(0.85, 0.92, 1.0) * exp(-kd * kd / 0.12) * 2.6;
    // Treble: small point lights that sparkle on the spike tips.
    for (int i = 0; i < 4; i++) {
        float fi = float(i);
        vec3 ld = normalize(vec3(sin(fi * 2.4 + 0.5), 0.3 + 0.3 * hash11(fi), cos(fi * 2.4 + 0.5)));
        float sp = pow(max(dot(d, ld), 0.0), 500.0);
        c += palette(0.95) * sp * (1.0 + 8.0 * uTreble * gAlive);
    }
    return c;
}

// Floor: a dark plate in a warm spotlight pool.
vec3 floorColor(vec2 xz) {
    float r = length(xz - vec2(0.1, 0.05));
    float spot = exp(-r * r * 0.5);
    vec3 c = palette(0.12) * 0.12 + palette(0.62) * 0.5 * spot * (0.7 + 0.4 * gEnergy + 0.15 * gSwell);
    // Soft shadow/ink stain around the pool.
    float rim;
    pool(xz * 0.93, rim);
    c *= mix(0.55, 1.0, smoothstep(0.95, 1.2, rim));
    return c;
}

// Far background: a gradient from palette(0.15) at the horizon to black.
vec3 background(vec3 rd) {
    float y = max(rd.y, 0.0);
    vec3 sweep = mix(palette(0.6), palette(0.8), 0.5 * gEnergy) * (0.16 + 0.62 * gEnergy + 0.1 * gSwell);
    return mix(sweep, palette(0.15) * 0.3, smoothstep(0.0, 0.5, y));
}

void main() {
    vec2 p = centered(vUv);
    gAlive = 1.0 - uSilence;
    gBeat = uBeat * uBeat * gAlive;
    gSwell = beatSwell() * gAlive;
    gBass = uBass * gAlive;
    vec4 envS = texelFetch(env, ivec2(0, 0), 0);
    gEnergy = envS.x;
    gSlowBass = envS.y;
    gRot = uMusicTime * 0.04;

    // Camera orbiting slowly, close enough that the pool fills about two
    // thirds of the width, looking down at it.
    float ca = uMusicTime * 0.05 * p_speed + 0.6;
    vec3 ro = vec3(1.62 * sin(ca), 0.86, 1.62 * cos(ca));
    vec3 ta = vec3(0.0, -0.06, 0.0);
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
        // Spike tips catch the light: a bright cap where a raised spike's
        // surface faces up.
        float tip = smoothstep(0.05, 0.22, pos.y - ph) * smoothstep(0.55, 0.95, n.y);
        col += mix(palette(0.95), vec3(1.0), 0.3) * tip * (0.6 + 0.8 * gEnergy + 0.5 * gSwell);
    } else {
        col = floorColor(pos.xz);
        // The floor sweeps up into a softly lit backdrop behind the pool
        // (warmer and brighter when the music is loud), so the black fluid
        // and its spikes stand out in silhouette.
        float far = 1.0 - exp(-max(length(pos.xz) - 1.15, 0.0) * 1.2);
        vec3 sweep = mix(palette(0.6), palette(0.8), 0.5 * gEnergy) * (0.16 + 0.62 * gEnergy + 0.1 * gSwell);
        col = mix(col, sweep, far);
    }
    col *= mix(1.0, 0.8, uSilence);
    fragColor = vec4(col, 1.0);
}
