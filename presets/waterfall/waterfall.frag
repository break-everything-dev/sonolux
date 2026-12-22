// Waterfall: the spectrum history as a spectrogram. Flat (the default):
// the newest row along the top, history flowing down. With perspective:
// a plane whose newest row runs along the bottom edge and whose rows
// recede towards a horizon, narrowing and fading with distance. Loud bins
// glow hot, quiet ones are transparent on the desktop.
//
// The music marks the history where it was heard (rows.frag), so every
// mark falls with its own sound. A kick makes the waterfall lurch forward
// and the rows it lands on burn hot across the bass; a snare flashes the
// newest edge white across its whole width and burns across the middle; a
// hi-hat glitters at the treble end. Each note strikes a white spark at its
// pitch as the key is pressed and leaves a bead on that row, so a melody
// falls as a string of beads. A riser makes the newest edge glow and
// shimmer where the riser sounds, deeper and hotter as it builds; the
// drop's first kick clears it and cools the history from before the drop,
// and for a while after a riser the picture burns hotter and the beats
// lurch harder.
#include "waterfall.glsl"

// Level of bin u (0..1 across the plane) at age a, shaped for display.
float level(float u, float a) {
    float v = history(u * SPAN, a) * p_intensity * (0.65 + 0.7 * u);
    // A contrast curve: quiet bins drop away, harmonics and peaks stand out.
    return clamp(pow(clamp(v, 0.0, 4.0), 1.5) * 1.4, 0.0, 1.5);
}

// Row `line` of the row buffer (0: the drum marks and the drop's cooling,
// 2: their slope) at history row jp (0 = newest, fractional), blended
// between rows by the buffer's linear filter.
vec4 marksAt(float jp, int line) {
    return texture(rows, vec2((clamp(jp, 0.0, HISTORY_SPAN) + 0.5) / 256.0, (float(line) + 0.5) / 3.0));
}

// Where each drum marks a row across the spectrum (weights for the kick,
// the snare and the hi-hat at u): the kick across the bass, the snare
// across the middle, the hi-hat at the treble end.
vec3 drumBands(float u) {
    return vec3(1.0 - smoothstep(0.24, 0.32, u),
                smoothstep(0.36, 0.44, u) * (1.0 - smoothstep(0.76, 0.84, u)),
                smoothstep(0.84, 0.9, u));
}

void main() {
    vec2 px = gl_FragCoord.xy;
    float W = uResolution.x;
    float top = uResolution.y * p_height;
    bool opaque = uTransparent < 0.5;
    float y = px.y / top;
    if (y > 1.0) {
        fragColor = opaque ? vec4(palette(0.0) * 0.5, 1.0) : vec4(0.0);
        return;
    }

    vec4 st = texelFetch(hits, ivec2(H_STATE, 0), 0);
    float build = st.x;
    float open = st.y;
    // The kick's surge: the history lurches forward from the newest edge
    // (the newest rows stretch, the middle of the plane moves on) and
    // settles; harder after a riser.
    vec4 slow = texelFetch(hits, ivec2(H_SLOW, 0), 0);
    float surge = 0.025 * min(slow.z, 1.3) * (1.0 + 0.4 * open);

    // Age (0 = now .. 1 = ~4 s ago), position across the spectrum u, and
    // a fade for the far end (the oldest quarter melts away). pxU and
    // pxRow: screen pixels per unit of u and per history row here.
    float age;
    float u;
    float fw;
    float far;
    float pxU;
    float pxRow;
    bool flatView = p_tilt < 0.02;
    if (flatView) {
        // Classic waterfall: the newest row along the top of the plane,
        // history flowing down.
        float s = 1.0 - y;
        age = s - surge * 4.0 * s * (1.0 - s);
        u = px.x / W;
        fw = 1.5 / W;
        far = smoothstep(1.0, 0.75, s);
        pxU = W;
        pxRow = top / HISTORY_SPAN / (1.0 - surge * 4.0 * (1.0 - 2.0 * s));
    } else {
        // Ground plane in perspective. Depth z is 1 at the bottom edge and
        // zFar at the top (the far edge looks 1 / zFar as wide); the
        // horizon sits yh plane-heights up. Age follows depth.
        float zFar = 1.0 + 3.0 * p_tilt;
        float yh = zFar / (zFar - 1.0);
        float z = yh / (yh - y);
        float s = (z - 1.0) / (zFar - 1.0);
        age = s - surge * 4.0 * s * (1.0 - s);
        u = 0.5 + (px.x / W - 0.5) * z;
        fw = 1.5 * z / W;
        // Perspective squeezes old rows into a thin band at the top, so
        // fade by screen height as well as by age.
        far = smoothstep(1.0, 0.55, s) * smoothstep(1.0, 0.75, y) * mix(1.0, 0.55, s);
        pxU = W / z;
        pxRow = yh * (zFar - 1.0) * top / (HISTORY_SPAN * z * z) / (1.0 - surge * 4.0 * (1.0 - 2.0 * s));
    }
    // Soft side edges, about 1.5 px wide at every depth.
    float sides = smoothstep(0.0, fw, u) * smoothstep(1.0, 1.0 - fw, u);

    // Neighbours a few bins either side: they sharpen the harmonics
    // (local contrast) and give the slope for the relief lighting.
    float du = 3.0 / (512.0 * SPAN);
    float v = level(u, age);
    float vl = level(u - du, age);
    float vr = level(u + du, age);
    float ridge = v - 0.5 * (vl + vr);
    float heat = clamp(0.75 * v + 1.3 * ridge, 0.0, 1.2);

    float jp = age * HISTORY_SPAN;
    vec4 mk = marksAt(jp, 0);
    // After a riser the picture burns a little hotter for a while; the
    // history from before a drop cools once the drop lands.
    heat *= (1.0 + 0.1 * open) * (1.0 - 0.6 * mk.w);

    // Drums: the rows each hit landed on burn hot, the kick across the
    // bass, the snare across the middle and the hi-hat at the treble end,
    // where it glitters (sparks that fall with the rows). The relief
    // lighting raises them like slabs on the landscape.
    vec3 bands = drumBands(u);
    bands.xy *= 1.0 + 0.35 * open;
    float headRow = uHistoryHead * 256.0 - 0.5;
    float cell = hash12(vec2(floor(u * 170.0), floor(mod(headRow - jp + 512.0, 256.0) * 0.5)));
    bands.z *= smoothstep(0.5, 0.7, cell);
    float drums = dot(mk.xyz, bands);
    heat += min(drums, 1.0) * (0.6 + 0.4 * clamp(v, 0.0, 1.0));
    float rim = clamp(drums - 1.0, 0.0, 1.0);

    // A riser: the newest edge glows and shimmers, deeper, hotter and
    // livelier as it builds (the shimmer rises towards the edge).
    float ageSec = jp / ROWS_PER_SEC;
    // Only where the riser sounds: it is noise in the upper half of the
    // spectrum, so the glow follows the live spectrum there and leaves the
    // empty low end dark. It warms towards the top of the palette but
    // never past it, so it does not white out.
    if (build > 0.02) {
        float where = smoothstep(0.3, 0.7, u) * smoothstep(0.02, 0.3, spectrum(u * SPAN));
        float shimmer = 1.0 + (0.25 + 0.5 * build) * noise(vec2(u * 24.0, ageSec * 9.0 + slow.w));
        float haze = where * smoothstep(0.02, 0.6, build) * exp(-ageSec / (0.1 + 0.5 * build)) * shimmer;
        heat += 0.9 * haze * max(1.0 - heat, 0.0);
    }

    // Notes: a white-hot bead with a soft glow where each key was struck
    // (the base of the note's own streak, at its pitch) falls with the row.
    float rb = 0.011 * top;
    int jn = int(clamp(floor(jp + 0.5), 0.0, HISTORY_SPAN));
    vec4 nt = texelFetch(rows, ivec2(jn, 1), 0);
    float bead = 0.0;
    float beadCore = 0.0;
    if (nt.y > 0.0) {
        float d = length(vec2((u - nt.x / SPAN) * pxU, (nt.z + jp - float(jn)) * pxRow));
        beadCore = nt.y * smoothstep(rb + 1.0, rb - 0.5, d);
        bead = nt.y * exp(-d * d / (2.0 * 4.0 * rb * rb));
    }
    heat += 0.5 * bead;
    // The moment a key is struck, a white spark flares at its pitch just
    // under the newest edge (a streak across, a shorter one down) and falls
    // with the row, fading within a fraction of a second; during a riser
    // it is bigger and lasts longer, so it shows through the riser's
    // light. Only the last three notes can still be sparking.
    float spark = 0.0;
    if (ageSec < 0.8) {
        float life0 = 0.22 + 0.2 * build;
        float rs = rb * (1.0 + 0.4 * build);
        float count = texelFetch(hits, ivec2(H_NOTE, 0), 0).a;
        for (int k = 0; k < 3; k++) {
            int si = H_NOTES + int(mod(count - float(k) + float(N_NOTES), float(N_NOTES)));
            vec4 sn = texelFetch(hits, ivec2(si, 0), 0);
            float life = exp(-sn.x / life0);
            if (sn.y <= 0.0 || life < 0.02) {
                continue;
            }
            float dx = (u - sn.z / SPAN) * pxU;
            float dy = (jp - sn.x * ROWS_PER_SEC - 3.0) * pxRow;
            float across = exp(-abs(dx) / (11.0 * rs)) * exp(-pow(dy / (0.6 * rs), 2.0));
            float down = exp(-abs(dy) / (4.5 * rs)) * exp(-pow(dx / (0.6 * rs), 2.0));
            float core = exp(-(dx * dx + dy * dy) / (8.0 * rs * rs));
            spark = max(spark, (0.6 + 0.4 * sn.y) * life * max(max(across, down), core));
        }
    }

    // Relief: light the plane like a landscape, from the front left. The
    // drum slabs take part.
    float shade = 1.0;
    if (p_relief > 0.0) {
        float da = 1.5 / 256.0;
        float ga = level(u, age + da) - level(u, age - da);
        float gd = dot(marksAt(jp, 2).xyz, bands);
        shade = 1.0 + p_relief * clamp(-1.2 * (vr - vl) + 2.0 * ga + 1.2 * gd, -0.5, 0.6);
    }

    // Heat. On the desktop, "dark" means transparent: quiet bins fade out
    // and colours start part-way up the palette, so nothing muddy sits over
    // the wallpaper. Opaque surfaces use the whole gradient.
    float h = clamp(heat, 0.0, 1.0);
    vec3 col;
    float a;
    // After a riser the middle tones run hotter (the ends stay put).
    if (opaque) {
        float t = 0.03 + 0.95 * h;
        col = palette(t + 0.18 * open * h * (1.0 - t));
        a = 1.0;
    } else {
        // A short ramp: cells are either clear or solid colour, never a
        // wide translucent haze over the wallpaper.
        float t = 0.34 + 0.64 * h;
        col = palette(t + 0.18 * open * h * (1.0 - t));
        a = smoothstep(0.15, 0.42, heat);
    }
    col = col * shade + vec3(1.0) * max(heat - 1.0, 0.0) * 1.5;

    // White-hot accents: the rim where a drum landed, a note's spark and
    // the core of its bead.
    vec3 hot = mix(palette(0.9), vec3(1.0), 0.55);
    col = mix(col, hot, clamp(rim * 1.3, 0.0, 1.0));
    float white = clamp(max(beadCore, 1.3 * spark), 0.0, 1.0);
    col = mix(col, mix(hot, vec3(1.0), 0.4), white);
    a = max(a, max(clamp(rim * 1.3, 0.0, 1.0), white));

    // "Now": a bright line along the newest row, lit by the current
    // spectrum, brighter as a riser builds.
    float edgePx = flatView ? top - px.y : px.y;
    float nowLevel = level(u, 0.0);
    float front = clamp(2.0 + 1.5 * nowLevel - edgePx, 0.0, 1.0)
        * (0.35 + 0.65 * clamp(nowLevel, 0.0, 1.0)) * (1.0 + 0.6 * build);
    col = mix(col, mix(palette(0.88), vec3(1.0), 0.45), clamp(front, 0.0, 1.0));
    a = max(a, clamp(front, 0.0, 1.0));

    // Snare: the newest edge flashes white across its whole width, a
    // bright line with a short glow below it that fades in ~0.15 s (the
    // kick's look is the lurch; this one is the snare's own).
    vec4 sn = texelFetch(hits, ivec2(H_SNARE, 0), 0);
    float crack = (0.6 + 0.4 * sn.b) * exp(-sn.r / 0.12);
    float flare = crack * (0.95 * exp(-edgePx / max(0.012 * top, 1.0)) + 0.4 * exp(-edgePx / (0.045 * top)));
    col = mix(col, mix(hot, vec3(1.0), 0.5), clamp(flare, 0.0, 1.0));
    a = max(a, clamp(flare, 0.0, 1.0));

    float k = sides * far * mix(1.0, 0.4, uSilence);
    vec3 rgb = col * a * k;
    float alpha = a * k;

    if (opaque) {
        // Window / full-screen: outside the plane, the palette's deepest shade.
        rgb += palette(0.0) * 0.5 * (1.0 - alpha);
        alpha = 1.0;
    }
    fragColor = vec4(rgb, alpha);
}
