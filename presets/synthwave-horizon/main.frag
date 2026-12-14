// Synthwave horizon: a striped sun over a neon wireframe terrain whose
// heights are the spectrum history. The newest spectrum appears at the
// horizon and rolls towards the viewer (60 rows per second), so the grid's
// cross lines are pinned to history rows and travel with the mountains.

#include "synthwave.glsl"

const float HORIZON = 0.02;   // screen height of the horizon (centred units)
const float FOCAL = 1.45;
const float CAM_H = 0.5;
const int STEPS = 44;

float rowAt(float z) {
    return rowAtAge(ageAt(z));
}

float terrain(vec2 xz) {
    // Left and right ranges share the spectrum but not the hills.
    vec2 lr = texture(heights, vec2(abs(xz.x) / XMAX, ageAt(xz.y))).rg;
    float h = xz.x < 0.0 ? lr.x : lr.y;
    // Keep the foreground low so the valley reads and the sun stays clear.
    return h * p_height * (0.35 + 0.65 * smoothstep(Z_NEAR, 6.0, xz.y));
}

// Sky: purple zenith to a hot horizon, a few stars.
vec3 sky(vec2 p) {
    float y = p.y - HORIZON;
    vec3 col = mix(palette(0.4) * 0.7, palette(0.0), smoothstep(0.0, 0.6, y));
    col = mix(col, palette(0.08) * 0.6, smoothstep(0.5, 1.0, y));
    // Stars, fading towards the horizon.
    vec2 q = p * 40.0;
    vec2 cell = floor(q);
    vec2 h = hash22(cell);
    float d = length(q - cell - 0.2 - 0.6 * h);
    float star = smoothstep(0.12, 0.0, d) * step(0.88, hash12(cell + 7.0));
    float tw = 0.7 + 0.3 * sin(uTime * (1.0 + 2.0 * h.x) + 6.0 * h.y) * (0.4 + uTreble);
    col += vec3(1.0, 0.85, 0.95) * star * tw * smoothstep(0.25, 0.7, y) * 0.8;
    return col;
}

// The sun: gradient disc, slits in its lower half that drift downwards,
// a soft halo. Beats make it swell a little.
vec3 sun(vec2 p, inout float cover) {
    float pulse = uBeat * uBeat;
    float r = 0.40 * p_sun * (1.0 + 0.035 * pulse + 0.03 * uBass);
    vec2 c = vec2(0.0, HORIZON + r * 0.42);
    vec2 d = p - c;
    float dist = length(d);
    float px = 2.0 / uResolution.y;
    float disc = 1.0 - smoothstep(r - px, r + px, dist);
    // v: 1 at the top of the disc .. 0 at the bottom.
    float v = clamp(d.y / r * 0.5 + 0.5, 0.0, 1.0);
    vec3 col = mix(palette(0.6), palette(0.97), smoothstep(0.2, 0.95, v));
    // Slits: thicker towards the bottom, scrolling down with the music.
    float band = (1.0 - v) * 10.0 + fract(uMusicTime * 0.15);
    float gap = smoothstep(0.78, 0.25, v) * 0.75 - 0.05;
    float slit = abs(fract(band) - 0.5) * 2.0;
    float aa = 0.08;
    float solid = gap > 0.0 ? smoothstep(gap - aa, gap + aa, slit) : 1.0;
    float k = disc * solid;
    cover = k;
    vec3 halo = palette(0.62) * (0.22 + 0.2 * uBass + 0.2 * pulse) * exp(-max(dist - r, 0.0) * 5.0)
              + palette(0.8) * 0.12 * exp(-max(dist - r, 0.0) * 1.5);
    return col * k * (0.95 + 0.25 * pulse) + halo * (1.0 - k * 0.6);
}

// Anti-aliased line strength for a periodic coordinate u (lines at integers).
// Anti-aliased line strength for a periodic coordinate u (lines at
// integers); fw is how much u changes across one pixel. Lines closer than a
// few pixels apart fade to their average brightness instead of aliasing.
float gridLine(float u, float fw, float width) {
    fw = max(fw, 1e-4);
    float d = abs(fract(u - 0.5) - 0.5) / fw;
    float l = clamp(width - d + 0.5, 0.0, 1.0) + 0.35 * exp(-d * d / (width * 6.0 + 4.0));
    float avg = clamp(width * fw * 0.6, 0.0, 0.18);
    return mix(l, avg, smoothstep(0.15, 0.45, fw));
}

void main() {
    vec2 p = centered();
    // A slow camera drift so even silence moves.
    float sway = 0.18 * sin(uMusicTime * 0.11);
    // On drops (loud, with busy mids) the camera dips with each beat, an
    // eased bob (0 on the beat frame, peaks ~90 ms later, gone by 250 ms).
    float bAge = 1.0 - sqrt(clamp(uBeat, 0.0, 1.0));
    float bob = uBeat > 0.0 ? sin(PI * bAge) * (1.0 - bAge) * 1.55 : 0.0;
    float dropness = smoothstep(0.7, 0.82, uEnergy) * smoothstep(0.28, 0.4, uMid) * (1.0 - uSilence);
    vec3 ro = vec3(sway, CAM_H + 0.04 * sin(uMusicTime * 0.17) - 0.07 * bob * dropness, 0.0);
    vec3 rd = vec3(p.x, p.y - HORIZON, FOCAL);
    rd = normalize(rd);

    float cover = 0.0;
    vec3 col = sky(p);
    col += sun(p, cover);
    // Glow along the horizon line.
    float hy = p.y - HORIZON;
    col += palette(0.62) * (0.18 + 0.2 * uEnergy) * exp(-abs(hy) * 30.0) * p_glow;

    // March the heightfield. The valley floor (height 0) is intersected
    // analytically, so the ground always reaches the horizon.
    float maxH = 3.2 * p_height + 0.2;
    float tFloor = rd.y < 0.0 ? -ro.y / rd.y : 1e9;
    float tMax = min(Z_FAR / rd.z, tFloor);
    if (rd.y > 0.0) {
        tMax = min(tMax, (maxH - ro.y) / rd.y);
    }
    float t = Z_NEAR / rd.z;
    float tPrev = t;
    bool hit = false;
    float pixA = 2.0 / (uResolution.y * FOCAL);   // pixel size, radians
    float closest = 1e9;                         // smallest gap / t seen
    float tClose = t;
    for (int i = 0; i < STEPS; i++) {
        if (t >= tMax) {
            break;
        }
        vec3 pos = ro + rd * t;
        float gap = pos.y - terrain(pos.xz);
        if (gap < 0.0) {
            hit = true;
            break;
        }
        if (gap / t < closest) {
            closest = gap / t;
            tClose = t;
        }
        tPrev = t;
        t = min(t + max(0.035 * t, gap * 0.65), tMax);
    }
    if (!hit && tFloor <= Z_FAR / rd.z && t >= tFloor) {
        hit = true;
        tPrev = t = tFloor;
    }

    if (hit) {
        // Refine the crossing by bisection.
        float a = tPrev;
        float b = t;
        for (int i = 0; i < 6; i++) {
            if (b - a < 1e-4) {
                break;
            }
            float m = 0.5 * (a + b);
            vec3 pos = ro + rd * m;
            if (pos.y < terrain(pos.xz)) {
                b = m;
            } else {
                a = m;
            }
        }
        t = 0.5 * (a + b);
        vec3 pos = ro + rd * t;
        float e = 0.02 + 0.004 * t;
        float h0 = terrain(pos.xz);
        float hx = terrain(pos.xz + vec2(e, 0.0));
        float hz = terrain(pos.xz + vec2(0.0, e));
        vec3 n = normalize(vec3(h0 - hx, e, h0 - hz));
        float hn = clamp(h0 / (1.6 * p_height + 0.01), 0.0, 1.0);

        // Dark surface, faintly lit by the sun ahead (rim on the ridges).
        vec3 surf = palette(0.05) * 0.5 + palette(0.3) * 0.25 * pow(max(n.y, 0.0), 4.0) * hn;
        surf += palette(0.55) * 0.18 * pow(clamp(1.0 - n.y, 0.0, 1.0), 3.0) * smoothstep(0.0, 0.3, hn);

        // Neon grid: lengthwise lines in x, cross lines pinned to history rows.
        float dens = p_grid;
        float foot = pixA * t;
        float graze = max(abs(dot(n, rd)), 0.03);
        float kx = 1.6 * dens;
        float kz = 255.0 / (Z_FAR - Z_NEAR) / 16.0 * dens;
        float lx = gridLine(pos.x * kx, kx * foot / mix(1.0, graze, 0.5), 0.9);
        float lz = gridLine(rowAt(pos.z) / 16.0 * dens, kz * foot / graze, 0.9);
        float line = clamp(max(lx, lz), 0.0, 1.5);
        // Line colour climbs the palette with height: peaks burn yellow.
        vec3 lineCol = palette(0.5 + 0.48 * hn);
        float near = exp(-t * 0.035);
        float lineI = (0.65 + 0.9 * hn + 0.4 * uBeat * uBeat * hn) * (0.4 + 0.6 * near) * p_glow;
        vec3 c = surf + lineCol * line * lineI;

        // The flat valley floor is glossy: it mirrors the sun.
        // (A soft vertical streak, as on a wet road.)
        if (n.y > 0.97) {
            vec3 r = reflect(rd, n);
            vec2 rp = vec2(r.x / r.z * FOCAL, r.y / r.z * FOCAL + HORIZON);
            float sr = 0.40 * p_sun;
            vec2 d = (rp - vec2(0.0, HORIZON + sr * 0.42)) * vec2(1.0, 0.22);
            float streak = exp(-max(length(d) - sr * 0.5, 0.0) * 9.0);
            float fres = 0.1 + 0.6 * pow(1.0 - max(-rd.y, 0.0), 8.0);
            c += mix(palette(0.62), palette(0.9), 0.3) * streak * fres * (0.35 + 0.2 * uBass + 0.2 * uBeat * uBeat);
        }

        // Haze towards the horizon.
        float fog = 1.0 - exp(-t * 0.055);
        vec3 fogCol = palette(0.35) * 0.5 + palette(0.6) * 0.08;
        col = mix(c, fogCol, fog * 0.8);
    }
    else if (closest < pixA * 1.5) {
        // Ray grazed a ridge: soft, anti-aliased neon rim on the silhouette.
        float rim = 1.0 - smoothstep(0.0, pixA * 1.5, closest);
        vec3 pos = ro + rd * tClose;
        float hn = clamp(terrain(pos.xz) / (1.6 * p_height + 0.01), 0.0, 1.0);
        vec3 rimCol = palette(0.5 + 0.48 * hn) * (0.5 + 0.6 * hn) * p_glow;
        float fog = 1.0 - exp(-tClose * 0.055);
        col = mix(col, mix(rimCol, col, fog * 0.8), rim);
    }
    // Calm at silence: dim slightly.
    col *= mix(1.0, 0.75, uSilence);
    fragColor = vec4(col, 1.0);
}
