// Wormhole: a ray-traced curving tube. Each pixel's ray is intersected with
// a cylinder whose centre line bends with depth (a few Newton steps), then
// shaded with panel seams, flowing light streaks and spectrum rings, fading
// into the bright light at the far end.
//
// What the music does, so that it can be seen: each kick punches the
// tunnel wide around you and sends a shock front from around you racing
// away down it, a ring of light through the honeycomb, while the far light
// flares; each snare lights a scatter of the nearer panels in the hot
// colours; hi-hats make a few panels glint; each note lights a lamp on the
// wall at the height of its pitch (low notes at the bottom, high ones at
// the top, mirrored left and right like the spectrum rings) that the tunnel
// then carries past you, so a melody climbs and falls along the walls;
// a riser builds step by step (travel.frag): the speed and the roll wind
// up, the rings and speed lines brighten and more and more streaks of
// light rush past, warp speed into the drop, whose first kick clears it.
// After a riser the tunnel stays wider and hazier for a while.
#include "wormhole.glsl"

const float R = 1.0;
const float FOCAL = 1.2;
const float DMAX = 90.0;
const int SLICES = 24;
const float SLICE_RATIO = 1.268;   // 0.3 * ratio^24 ~ DMAX

// The kick's shock front: its depth ahead of the viewer and its strength
// (set at the start of main, read by wallR).
float gShockD;
float gShockA;

// How far the kick punches the walls around the viewer outwards (0..1),
// and how open the tunnel is after a riser (0..1).
float gThrob;
float gOpen;

// Tube radius at depth d: the kick widens the tunnel around you for a
// moment (the near walls jump outwards, like a punch of magnification),
// and the shock front swells the wall as it races away. Its width grows
// with its depth, so the depth slices always resolve it.
float wallR(float d) {
    float x = (d - gShockD) / (0.3 * gShockD);
    return R * (1.0 + 0.12 * gOpen + 0.15 * gShockA * exp(-x * x) + 0.15 * gThrob * (1.0 - smoothstep(2.0, 7.0, d)));
}

// Angle between two directions around the tube, 0..PI.
float angleDist(float x, float y) {
    return abs(mod(x - y + PI, TAU) - PI);
}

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
    vec4 tr = texelFetch(travel, ivec2(S_TRAVEL, 0), 0);
    float Z = tr.x;
    float energy = tr.y;
    float bass = tr.z;
    float roll = tr.w;
    vec4 kick = texelFetch(travel, ivec2(S_KICK, 0), 0);
    vec4 snare = texelFetch(travel, ivec2(S_SNARE, 0), 0);
    vec4 hat = texelFetch(travel, ivec2(S_HAT, 0), 0);
    vec4 motion = texelFetch(travel, ivec2(S_MOTION, 0), 0);
    float speed = motion.x;
    float build = motion.y;
    gOpen = motion.z;

    // Kick: the shock front leaves from right around you and races away,
    // fast at first (on screen it shrinks at an even pace towards the far
    // light), fading over about a third of a second. Its light fades as it
    // goes deep, so the middle of the picture never jumps in brightness.
    float kAmp = kick.b * exp(-kick.r / 0.3);
    gShockD = 1.7 * exp(5.0 * min(kick.r, 2.0));
    float kLight = kAmp * (1.0 - smoothstep(3.5, 9.0, gShockD));
    gShockA = kAmp;
    gThrob = kick.b * exp(-kick.r / 0.22);
    float kFlare = kick.b * exp(-kick.r / 0.25) * smoothstep(0.0, 0.1, kick.r);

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
        float g = length(rd.xy / rd.z * di - bendAt(Z, di, c0, tng)) - wallR(di);
        if (g > 0.0) {
            float lo = dPrev;
            float hi = di;
            float glo = gPrev;
            float ghi = g;
            for (int k = 0; k < 4; k++) {
                float m = lo + (hi - lo) * clamp(-glo / (ghi - glo), 0.05, 0.95);
                float gm = length(rd.xy / rd.z * m - bendAt(Z, m, c0, tng)) - wallR(m);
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
    float rowsPerFrame = speed * clamp(uDelta, 0.0, 0.1) * N * STRETCH / (TAU * R) / (0.5 * HS.y);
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

    // The shock front's band of light on the wall: just beyond the swell,
    // where the wall faces you.
    float sx = (d - 1.05 * gShockD) / (0.07 * gShockD);
    float shock = kLight * exp(-sx * sx) * smoothstep(1.0, 1.6, d);

    vec3 wall = palette(0.16) * 0.2;
    // Seams ("lead lines") glow in the hot end of the palette; treble makes
    // them sparkle.
    float sparkle = 1.0 + 1.5 * uTreble * mix(pow(hash12(vec2(mod(hid.x, 2.0 * N), mod(hid.y, 4096.0)) + 3.0), 4.0), 0.2, mb);
    vec3 hot = palette(0.9);
    wall += mix(hot, vec3(1.0), 0.2) * (seam * 1.3 + seamAvg) * (0.6 + 0.9 * energy) * sparkle;
    wall += panelColor(cf) * panel * 0.9;
    // Speed lines; a riser brightens them as it builds.
    wall += palette(hue) * streak * (0.5 + 0.6 * energy) * (1.0 + 0.8 * build);

    vec2 cellKey = vec2(mod(hid.x, 2.0 * N), mod(hid.y, 4096.0));

    // Hi-hats: a few panels glint white, a different few on each hit (not
    // the big panels right beside you, where a glint would be a blob).
    float hAmp = hat.b * exp(-hat.r / 0.08) * smoothstep(1.5, 3.0, d);
    float hPick = step(0.93, hash33(vec3(cellKey, hat.a + 101.0)).x) * (1.0 - mb);
    wall += vec3(1.0) * hAmp * hPick * (2.5 * exp(-dot(hg, hg) / 0.015) + 1.2 * seam);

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
    // A riser makes them blaze as they rush past.
    wall += ringCol * (ring * (1.6 + 5.0 * s) + ringGlow * (0.2 + 1.8 * s * s)) * (1.0 + 1.2 * shock + 1.0 * build) * ringNear;

    // Walls right beside the viewer are dimmer (depth cue).
    wall *= 0.3 + 0.7 * smoothstep(1.0, 16.0, d);

    // A riser: streaks of light rush along the walls, more lanes of them
    // and brighter as it builds. Each lane of the wall carries dashes about
    // nine units apart, long enough that they never seem to stand still or
    // run backwards at warp speed.
    float laneU = a / TAU * 48.0;
    float lane = floor(laneU);
    float laneH = hash12(vec2(lane + 100.0, 7.0));
    float laneW = max(fwidth(laneU), 0.08);
    float dash = pow(0.5 + 0.5 * sin(zw * 0.7 + laneH * TAU), 6.0);
    float warp = build * step(1.0 - 0.6 * build, laneH) * dash
               * exp(-pow((fract(laneU) - 0.5) / laneW, 2.0)) * min(1.0, 0.25 / laneW)
               * smoothstep(1.0, 2.0, d) * (1.0 - smoothstep(10.0, 25.0, d));
    wall += mix(palette(0.5), vec3(1.0), 0.5) * warp * 1.8;

    // Snare: a scatter of the nearer panels (a different one each hit)
    // lights in the hot colours. They take the colour rather than adding
    // to the cyan, so it stays saturated. Far away the cells are so small
    // that lighting them would light the whole middle of the picture.
    float sAmp = snare.b * exp(-snare.r / 0.2);
    float sNear = 1.0 - smoothstep(2.5, 5.0, d);
    float sPick = step(0.85, hash33(vec3(cellKey, snare.a + 17.0)).x);
    float crackle = mix(sPick * (0.5 + 0.5 * smoothstep(0.5, 0.05, hexD)), 0.06, mb);
    wall = mix(wall, palette(0.8) * 1.2, clamp(sAmp * crackle, 0.0, 1.0) * 0.85 * sNear);

    // The kick's shock front stays bright close to you.
    wall += mix(hot, vec3(1.0), 0.5) * shock * (0.25 + 0.7 * seam + 0.35 * panel + 0.2 * streak);

    // Notes: lamps on the wall, by pitch, carried past you by the tunnel.
    // They light whole cells (keys on the wall); a soft glow around them
    // keeps them readable when the panels blur at speed.
    float cellZ = (hp.y - hg.y) / (N * STRETCH / (TAU * R));
    float cellAng = (hp.x - hg.x) / N * TAU;
    float lamps = 0.0;
    for (int j = 0; j < LAMPS; j++) {
        vec4 L = texelFetch(travel, ivec2(S_LAMPS + j, 0), 0);
        // Bright as the key is struck, then a dimmer afterglow, so each
        // note of a fast run shows on its own. In a riser the analyzer
        // finds fewer notes, so the afterglow lasts longer.
        float amp = L.w * (0.65 * exp(-L.z / 0.12) + 0.3 * exp(-L.z / (0.5 + 0.7 * build)));
        if (amp < 0.01) {
            continue;
        }
        float side = PI * (0.1 + 0.8 * L.y);    // angle from the bottom
        float dzC = mod(cellZ - L.x + 0.5 * PERIOD, PERIOD) - 0.5 * PERIOD;
        float dzS = mod(zw - L.x + 0.5 * PERIOD, PERIOD) - 0.5 * PERIOD;
        float daC = min(angleDist(cellAng, -0.5 * PI + side), angleDist(cellAng, -0.5 * PI - side));
        float daS = min(angleDist(a, -0.5 * PI + side), angleDist(a, -0.5 * PI - side));
        float cellLit = exp(-daC * daC / 0.04 - dzC * dzC / 0.3) * (0.5 + 0.5 * smoothstep(0.5, 0.1, hexD));
        float soft = exp(-daS * daS / 0.09 - dzS * dzS / 0.8);
        lamps += amp * (mix(cellLit, 0.5 * soft, mb) + 0.2 * soft);
    }
    // Brighter as a riser builds, so they show through its blur and light.
    wall += mix(palette(0.5), vec3(1.0), 0.6) * lamps * 1.4 * (1.0 + 0.8 * build) * smoothstep(0.8, 2.0, d);

    // --- Far light and haze ------------------------------------------------
    // A white-hot core at the far end; the fog towards it takes the core's
    // colour, so the tunnel looks lit from inside rather than murky.
    vec3 core = mix(palette(0.5), vec3(1.0), 0.5);
    float coreLevel = 1.0 + 0.5 * energy + 0.25 * build + 0.15 * kFlare;
    // Hazier after a riser: the far walls melt into the light sooner.
    float fog = hit ? 1.0 - exp(-d * 0.022 * (1.0 + 1.2 * gOpen)) : 1.0;
    vec3 col = mix(wall, core * coreLevel * 0.6, fog);
    // Glow from the exit, centred on where the tube leads.
    vec2 ahead = bendAt(Z, 35.0, c0, tng) / 35.0 * FOCAL;   // screen position of the far end
    float r = length(rot(roll) * p - ahead);
    float coreSize = 0.06 + 0.05 * bass + 0.03 * kFlare + 0.025 * build;
    col += core * (1.1 * exp(-r / coreSize) + 0.3 * exp(-r / (coreSize * 5.0))) * coreLevel;

    col *= mix(1.0, 0.6, uSilence);
    fragColor = vec4(col, 1.0);
}
