// Wormhole: a ray-traced curving tube. Each pixel's ray is intersected with
// a cylinder whose centre line bends with depth (a few Newton steps), then
// shaded with panel seams, flowing light streaks and spectrum rings, fading
// into the bright light at the far end.
#include "wormhole.glsl"

const float R = 1.0;
const float FOCAL = 1.2;
const float DMAX = 90.0;
const int SLICES = 24;
const float SLICE_RATIO = 1.268;   // 0.3 * ratio^24 ~ DMAX

// Tunnel centre line (periodic in z: wavelengths ~90 and ~150 units).
vec2 path(float z) {
    float w = TAU / PERIOD;
    return p_twist * vec2(3.2 * sin(z * w * 728.0) + 1.2 * sin(z * w * 437.0 + 1.0),
                          2.4 * cos(z * w * 512.0) + 0.9 * sin(z * w * 1093.0 + 2.0));
}

// Lateral offset of the centre line at depth d ahead of the camera, relative
// to the camera, with most of the initial direction removed so the tube
// starts straight ahead and visibly curves away. `c0` and `tangent` are the
// path and its slope at the camera (computed once per pixel).
vec2 bendAt(float Z, float d, vec2 c0, vec2 tangent) {
    return path(Z + d) - c0 - tangent * d * 0.85;
}

// Spectrum around the ring: bass at the bottom, treble at the top,
// mirrored left/right. a = angle in -PI..PI (0 = right).
float ringFreq(float a) {
    float u = abs(a + 0.5 * PI);           // 0 at the bottom
    u = u > PI ? TAU - u : u;              // 0..PI
    return u / PI;
}

// Colour roles (kept to distinct palette regions: mixing across the whole
// palette gives muddy in-between tones). Panels glow in the cool middle of
// the palette, rings and seams in its hot top 20 %, the core is white-hot.
vec3 panelColor(float f) {
    return palette(0.4 + 0.15 * smoothstep(0.2, 0.8, f));
}
vec3 ringColor(float f) {
    return palette(0.8 + 0.2 * f);
}

void main() {
    vec2 p = centered();
    vec4 tr = texelFetch(travel, ivec2(0, 0), 0);
    float Z = tr.x;
    float energy = tr.y;
    float bass = tr.z;
    float roll = tr.w;

    vec3 rd = normalize(vec3(rot(roll) * p, FOCAL));

    // Find where the ray leaves the bent tube: walk depth slices (geometric
    // spacing) until the ray is outside, then refine with a few secant steps.
    // Rays that stay inside up to DMAX look into the far light.
    vec2 c0 = path(Z);
    vec2 tng = (path(Z + 0.5) - c0) / 0.5;
    float dPrev = 0.0;
    float gPrev = -R;
    float d = DMAX;
    bool hit = false;
    float di = 0.3;
    for (int i = 0; i < SLICES; i++) {
        di *= SLICE_RATIO;
        float g = length(rd.xy / rd.z * di - bendAt(Z, di, c0, tng)) - R;
        if (g > 0.0) {
            float lo = dPrev;
            float hi = di;
            float glo = gPrev;
            float ghi = g;
            for (int k = 0; k < 4; k++) {
                float m = lo + (hi - lo) * clamp(-glo / (ghi - glo), 0.05, 0.95);
                float gm = length(rd.xy / rd.z * m - bendAt(Z, m, c0, tng)) - R;
                if (gm > 0.0) {
                    hi = m;
                    ghi = gm;
                } else {
                    lo = m;
                    glo = gm;
                }
            }
            d = lo + (hi - lo) * clamp(-glo / (ghi - glo), 0.0, 1.0);
            hit = true;
            break;
        }
        dPrev = di;
        gPrev = g;
    }
    vec2 q = rd.xy / rd.z * d - bendAt(Z, d, c0, tng);
    float zw = Z + d;                 // world depth
    float a = atan(q.y, q.x);         // angle around the tube

    // --- Wall --------------------------------------------------------------
    float pxz = max(fwidth(zw), 1e-4);

    // Hexagonal panels, N around the tube (periodic in angle).
    const float N = 20.0;
    const float STRETCH = 0.4;
    // Panels are stretched along the tube (STRETCH < 1), which reads as speed
    // and keeps the per-frame motion of the pattern small.
    vec2 hp = vec2(a / TAU * N, zw * N * STRETCH / (TAU * R));
    const vec2 HS = vec2(1.0, 1.7320508);
    vec2 ha = mod(hp, HS) - 0.5 * HS;
    vec2 hb = mod(hp - 0.5 * HS, HS) - 0.5 * HS;
    vec2 hg = dot(ha, ha) < dot(hb, hb) ? ha : hb;      // offset from the cell centre
    // Integer cell coordinates (rounded so the hash is stable inside a cell).
    vec2 hid = vec2(round((hp.x - hg.x) * 2.0), round((hp.y - hg.y) / (0.5 * HS.y)));
    float hexD = max(abs(hg.x), abs(hg.x) * 0.5 + abs(hg.y) * 0.8660254);
    float edge = 0.5 - hexD;                              // 0 on the seams
    float cellPx = pxz * N * STRETCH / (TAU * R);         // cell units per pixel
    float seam = exp(-edge / max(cellPx * 1.2, 0.02)) * smoothstep(0.6, 0.15, cellPx);
    float seamAvg = smoothstep(0.15, 0.6, cellPx) * 0.12;

    // Motion blur: at speed the panels slide by about a row per frame, which
    // reads as flicker (temporal aliasing). Fade the cell pattern into its
    // average along the direction of travel as the per-frame motion grows,
    // so fast passages turn the honeycomb into streaks of light instead.
    float rowsPerFrame = travelSpeed(energy) * clamp(uDelta, 0.0, 0.1) * N * STRETCH / (TAU * R) / (0.5 * HS.y);
    float mb = smoothstep(0.2, 0.7, rowsPerFrame);
    seam = mix(seam, 0.15, mb);

    // Panels light up as a spectrum display around the tube.
    float cellA = mod(hid.x * 0.5 / N * TAU + PI, TAU) - PI;
    float cf = ringFreq(cellA);
    float cs0 = spectrum(0.03 + 0.9 * cf);
    float hh = hash12(vec2(mod(hid.x, 2.0 * N), mod(hid.y, 4096.0)));
    float lit = smoothstep(hh - 0.15, hh + 0.15, cs0 * 0.8);   // fades, never toggles
    // A few panels always glow faintly (slowly breathing), so quiet passages
    // still show a lit tunnel rather than black walls.
    float idle = 0.55 * smoothstep(0.4, 0.85, hh) * (0.6 + 0.4 * sin(uTime * 0.7 + hh * 40.0));
    float panel = max(lit, idle) * (0.35 + 0.65 * smoothstep(0.5, 0.0, hexD)) * (0.7 + 0.8 * cs0);
    float panelBlur = max(clamp(cs0 * 0.8, 0.0, 1.0), 0.06) * 0.58 * (0.7 + 0.8 * cs0);
    panel = mix(panel, panelBlur, mb);

    // Flowing energy streaks over the panels (speed lines).
    float swirl = a + zw * 0.035 * p_twist;
    // (Sums of sines: periodic around the tube and much cheaper than noise.)
    float n1 = 0.6 * sin(swirl * 3.0 + 2.0 * sin(zw * 0.09 + swirl * 2.0) + zw * 0.05)
             + 0.4 * sin(swirl * 7.0 - 1.5 * sin(zw * 0.21 - swirl) - zw * 0.11);
    float streak = clamp(0.3 + 0.6 * n1, 0.0, 1.0);
    streak = streak * streak * streak;
    float hue = 0.42 + 0.14 * (0.5 + 0.5 * sin(swirl * 2.0 + zw * 0.02 + uTime * 0.05));

    // Beat pulse: a soft band of light that starts deep in the tunnel and
    // travels towards the viewer while the beat decays. Its brightness is
    // eased in and out (b * (1 - b) is 0 on the beat frame, peaks halfway
    // through the decay), and walls near the viewer never take it, so the
    // screen never jumps in brightness from one frame to the next.
    float b = clamp(uBeat, 0.0, 1.0);
    float front = 8.0 + 40.0 * b;
    float pulse = 4.0 * b * (1.0 - b) * exp(-abs(d - front) * 0.25) * smoothstep(3.0, 12.0, d);

    vec3 wall = palette(0.16) * 0.2;
    // Seams ("lead lines") glow in the hot end of the palette; treble makes
    // them sparkle.
    float sparkle = 1.0 + 1.5 * uTreble * mix(pow(hash12(vec2(mod(hid.x, 2.0 * N), mod(hid.y, 4096.0)) + 3.0), 4.0), 0.2, mb);
    vec3 hot = palette(0.9);
    wall += mix(hot, vec3(1.0), 0.2) * (seam * 1.3 + seamAvg) * (0.6 + 0.9 * energy) * sparkle;
    wall += panelColor(cf) * panel * 0.9;
    wall += palette(hue) * streak * (0.5 + 0.6 * energy);

    // Spectrum rings: 64 segments, bass at the bottom, treble at the top.
    float spacing = 7.0 / p_rings;
    float rz = zw / spacing;
    float useg = a / TAU * 64.0;
    float segA = (floor(useg) + 0.5) / 64.0 * TAU;
    float f = ringFreq(segA);
    float s = spectrum(0.03 + 0.9 * f);
    float segPx = max(fwidth(useg), 1e-3);
    float segMask = smoothstep(0.5 - segPx, 0.5 - 0.12 - segPx, abs(fract(useg) - 0.5)) ;
    segMask = mix(segMask, 0.7, smoothstep(0.1, 0.4, segPx));
    // Box-filtered ring band (world units), so distant rings thin out
    // smoothly instead of flickering; rings right beside you fade out.
    float zr = abs(fract(rz + 0.5) - 0.5) * spacing;
    float hw = 0.05 + 0.2 * s;
    float ring = clamp((hw + 0.5 * pxz - zr) / pxz, 0.0, 1.0) * min(1.0, 2.0 * hw / pxz) * segMask;
    float ringGlow = exp(-zr * (3.0 - 1.5 * s));
    float ringNear = smoothstep(1.0, 4.5, d);

    vec3 ringCol = ringColor(f);
    wall += ringCol * (ring * (1.6 + 5.0 * s) + ringGlow * (0.2 + 1.8 * s * s)) * (1.0 + 1.2 * pulse) * ringNear;
    wall += hot * pulse * (0.35 * streak + 0.8 * seam + 0.4 * panel + 0.15);

    // Walls right beside the viewer are dimmer (depth cue).
    wall *= 0.3 + 0.7 * smoothstep(1.0, 16.0, d);

    // --- Far light and haze ------------------------------------------------
    // A white-hot core at the far end; the fog towards it takes the core's
    // colour, so the tunnel looks lit from inside rather than murky.
    vec3 core = mix(palette(0.5), vec3(1.0), 0.5);
    float coreLevel = 1.0 + 0.5 * energy;
    float fog = hit ? 1.0 - exp(-d * 0.022) : 1.0;
    vec3 col = mix(wall, core * coreLevel * 0.6, fog);
    // Glow from the exit, centred on where the tube leads.
    vec2 ahead = bendAt(Z, 35.0, c0, tng) / 35.0 * FOCAL;   // screen position of the far end
    float r = length(rot(roll) * p - ahead);
    float coreSize = 0.06 + 0.08 * bass;
    col += core * (1.1 * exp(-r / coreSize) + 0.3 * exp(-r / (coreSize * 5.0))) * coreLevel;

    col *= mix(1.0, 0.6, uSilence);
    fragColor = vec4(col, 1.0);
}
