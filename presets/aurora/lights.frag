// Aurora curtains, rendered at half resolution into an HDR buffer.
//
// Each curtain is an infinitely thin vertical sheet standing on a wavy
// footprint curve z = depth(x) in the ground plane, between a bright lower
// edge and rays that fade upwards. For every pixel we walk the view ray's
// footprint through the curtain's depth band, find where it crosses the
// sheet, and add light there. Sheets seen edge-on (folds) get brighter, as
// real curtains do.
#include "aurora.glsl"

const int STEPS = 16;

// Footprint of curtain k as a parametric curve in the ground plane
// (x, z) at parameter t (roughly the x position). A trochoid term makes the
// sheet curl back on itself in places, which is what gives aurorae their
// bright folds; the folds travel along the curtain with the sway phase.
vec2 curtainP(float k, float t, float T, float sway, float bass) {
    float ph = k * 2.17 + uSeed * 6.0;
    float z0 = 5.0 + k * 3.0;
    float bend = (1.0 + 0.9 * k) * (0.6 * sin(0.21 * t + 0.05 * T + ph)
                                  + 0.4 * sin(0.47 * t - 0.07 * T + 1.7 * ph));
    // The bass deepens a slow wave that travels along the curtain.
    bend += (0.2 + 0.6 * bass) * sin(0.7 * t - 0.6 * sway + ph);
    // Curl radius varies along the curtain: flat stretches and tight folds.
    float c = (0.85 + 0.5 * k) * smoothstep(0.25, 0.85, vnoise1(t * 0.19 + 0.02 * T + k * 7.0));
    float th = 1.45 * t - sway + ph;
    return vec2(t + c * sin(th), z0 + bend + 0.8 * c * cos(th));
}

// Light from curtain k along this pixel's ray (horizontal direction dh,
// elevation slope `slope`).
vec3 curtain(float k, vec2 dh, float slope, float T, Env e) {
    float z0 = 5.0 + k * 3.0;
    float spread = 2.3 + 1.4 * k;           // max |bend| + curl
    float tanX = dh.x / dh.y;
    float tc = z0 * tanX;
    float margin = spread * abs(tanX) + 1.6;
    float t0 = tc - margin;
    float dt = 2.0 * margin / float(STEPS);

    vec3 acc = vec3(0.0);
    vec2 P = curtainP(k, t0, T, e.sway, e.bass);
    float side = dh.x * P.y - dh.y * P.x;
    for (int i = 1; i <= STEPS; i++) {
        float t1 = t0 + dt * float(i);
        vec2 Q = curtainP(k, t1, T, e.sway, e.bass);
        float sideQ = dh.x * Q.y - dh.y * Q.x;
        if (sideQ * side < 0.0) {
            float f = side / (side - sideQ);
            vec2 X = mix(P, Q, f);
            float sDist = dot(X, dh);
            float h = sDist * slope;
            float u = t1 - dt * (1.0 - f) + k * 37.0;   // position along the curtain

            // Edge-on stretches of the sheet glow brighter.
            vec2 seg = Q - P;
            vec2 tng = seg / max(length(seg), 1e-5);
            float sinT = abs(tng.x * dh.y - tng.y * dh.x);
            float fold = 1.0 / sqrt(sinT * sinT + 0.08);

            // Vertical rays: texture along the curtain only. The treble
            // phase moves the fine rays (shimmer).
            float r1 = vnoise1(u * 2.3 + 0.04 * T);
            float r2 = vnoise1(u * 7.1 - e.shimmer);
            float rays = r1 * 0.6 + r2 * 0.4;
            rays = rays * rays * (3.0 - 2.0 * rays);

            // Lower edge altitude wanders a little along the curtain.
            float hb = 1.05 + 0.5 * k + 0.4 * vnoise1(u * 0.31 + 0.03 * T);
            float dh_ = h - hb;
            // Soft lower edge: the light fades in over a short height
            // instead of ending in a hard horizontal cut (which shows over
            // light wallpapers); the bright band sits just above it.
            float base = smoothstep(-0.24, 0.03, dh_);
            base *= base;
            float up = max(dh_, 0.0);
            float len = (0.5 + 2.2 * rays * rays) * (0.7 + 0.45 * e.mids + 0.5 * e.energy);
            float vert = base * (exp(-up / len) + 0.7 * exp(-up / 0.22) + 0.45 * exp(-up / 0.05));

            // Bright and dim stretches along the curtain.
            float patchy = smoothstep(0.12, 0.7, vnoise1(u * 0.17 + 0.03 * T + k * 5.0));

            float intensity = vert * (0.3 + 0.7 * rays) * patchy * fold;
            // Beats brighten the lower edge (eased, not a flash).
            intensity *= 1.0 + 0.7 * uBeat * uBeat * exp(-up / 0.4);

            // Colour by altitude: green base, teal body, pink-violet tops.
            float hf = clamp(up / 3.2, 0.0, 1.0);
            vec3 col = mix(palette(0.76), palette(0.6), smoothstep(0.0, 0.35, hf));
            col = mix(col, palette(1.0) * 0.8, smoothstep(0.3, 0.95, hf) * 0.85);
            // A pink lower fringe on lively passages.
            float fringe = (1.0 - smoothstep(0.0, 0.12, dh_)) * base * (0.1 + 0.5 * e.bass);
            col = mix(col, palette(1.0), fringe);

            // Distant curtains are fainter; nothing behind the viewer.
            float fog = exp(-0.045 * sDist) * step(0.0, sDist);
            acc += col * intensity * fog;
        }
        P = Q;
        side = sideQ;
    }
    return acc;
}

void main() {
    vec2 p = centered(vUv);
    float H = horizonY();
    vec3 rd = vec3(p.x, p.y - H, FOCAL);
    float hl = length(rd.xz);
    vec2 dh = rd.xz / hl;
    float slope = rd.y / hl;
    if (slope <= 0.004) {
        fragColor = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    Env e = readEnv();
    float T = uMusicTime * p_speed;

    vec3 light = vec3(0.0);
    int n = clamp(p_curtains, 1, 3);
    for (int k = 0; k < 3; k++) {
        if (k >= n) {
            break;
        }
        // The nearest curtain is the brightest.
        light += curtain(float(k), dh, slope, T, e) * (1.0 - 0.15 * float(k));
    }
    // Mids carry the intensity; quiet passages keep a faint curtain (about a
    // quarter of the groove's brightness) and silence a slow, dim glow.
    float level = max(0.72, 0.14 + 0.9 * e.mids + 0.9 * e.energy) * mix(1.0, 0.4, uSilence) * p_brightness;
    // Curtains fade out towards the left and right frame edges: a fold seen
    // edge-on right at the border otherwise reads as a bright seam.
    float edge = smoothstep(0.0, 0.05, vUv.x) * smoothstep(1.0, 0.95, vUv.x);
    fragColor = vec4(light * level * edge, 1.0);
}
