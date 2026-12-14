// Neon skyline: sky with city-lit clouds, two hazy background skylines
// (parallax), a front row of spectrum towers with windows, rooftop neon and
// vertical signs, a wet street that mirrors everything, and rain.
#include "skyline.glsl"

const float STREET_Y = -0.42;

vec4 envelopes() {
    return texelFetch(levels, ivec2(ENV_TEXEL, 0), 0);
}

// Searchlights: soft beams sweeping up from behind the skyline. They stay
// dark in quiet passages, appear with the groove and sweep faster and
// brighter at the drop; beats make them swell (eased).
vec3 searchlights(vec2 p, vec4 env) {
    float amt = smoothstep(0.25, 0.75, env.x) * (1.0 + 0.3 * beatSwell());
    if (amt <= 0.0) {
        return vec3(0.0);
    }
    vec3 c = vec3(0.0);
    vec3 beamCol = mix(palette(0.5), vec3(1.0), 0.35);
    for (int k = 0; k < 3; k++) {
        float fk = float(k);
        vec2 o = vec2((fk - 1.0) * 0.95 * uAspect * 0.6 + 0.15 * sin(fk * 4.0), STREET_Y + 0.2);
        float ang = 0.55 * sin(env.w * (1.0 + 0.23 * fk) + fk * 2.1);
        vec2 dir = vec2(sin(ang), cos(ang));
        vec2 q = p - o;
        float along = dot(q, dir);
        if (along <= 0.0) {
            continue;
        }
        float across = abs(q.x * dir.y - q.y * dir.x);
        float w = 0.015 + 0.08 * along;
        float beam = exp(-across * across / (w * w)) * exp(-along * 0.7) * smoothstep(0.0, 0.15, along);
        c += beamCol * beam;
    }
    return c * amt * 0.5;
}

// --- Sky -------------------------------------------------------------------
vec3 sky(vec2 p) {
    vec4 env = envelopes();
    float h = p.y - STREET_Y;
    vec3 col = mix(palette(0.22) * 0.55, palette(0.0) * 0.8, smoothstep(0.0, 1.1, h));
    // City glow low in the sky: it brightens with the music.
    float cityGlow = 0.5 + 1.6 * env.x * env.x + 0.35 * beatSwell();
    col += (palette(0.78) * 0.16 * exp(-h * 3.0) + palette(0.55) * 0.06 * exp(-h * 1.5)) * cityGlow;
    // A hazy moon high on the left (the cool accent against the pink neon).
    vec2 mc = vec2(-0.55 * uAspect, 0.6);
    float md = length(p - mc);
    float px = 2.0 / uResolution.y;
    vec3 moonCol = mix(palette(0.5), vec3(1.0), 0.75);
    col += moonCol * (0.06 * exp(-md / 0.35) + 0.08 * exp(-md / 0.1));
    // Disc with soft limb darkening and faint maria.
    float limb = sqrt(clamp(1.0 - md * md / (0.065 * 0.065), 0.0, 1.0));
    float maria = 0.85 + 0.15 * noise((p - mc) * 40.0 + 7.0);
    col = mix(col, moonCol * (0.55 + 0.35 * limb) * maria, clamp((0.065 - md) / px + 0.5, 0.0, 1.0));
    col += searchlights(p, env);
    // Clouds lit from below by the city, and drifting across the moon.
    float c = fbm(vec2(p.x * 1.2 + uTime * 0.008, p.y * 3.5), 3);
    float cloud = smoothstep(-0.05, 0.5, c) * smoothstep(1.2, 0.2, h);
    col = mix(col, col * 0.55, smoothstep(0.1, 0.6, c) * smoothstep(0.35, 0.0, md));
    col += mix(palette(0.78), palette(0.25), 0.5) * cloud * 0.12 * cityGlow;
    return col;
}

// --- Background skylines (static silhouettes, sparse dim windows) ----------
// Returns (rgb, coverage) for a layer with slot width `slot`.
vec4 backLayer(vec2 p, float slot, float hMin, float hMax, float seed, vec3 tint) {
    float i = floor(p.x / slot);
    float h1 = hash11(i * 1.37 + seed);
    float top = STREET_Y + mix(hMin, hMax, h1 * h1);
    if (p.y > top) {
        return vec4(0.0);
    }
    float px = 2.0 / uResolution.y;
    float lx = fract(p.x / slot);
    float edge = smoothstep(0.0, px / slot, lx) * smoothstep(1.0, 1.0 - px / slot, lx);
    float cover = clamp((top - p.y) / px + 0.5, 0.0, 1.0);
    // Sparse windows.
    vec2 w = vec2(p.x / (slot * 0.2), (p.y - STREET_Y) / 0.03);
    vec2 wc = floor(w);
    vec2 wf = fract(w);
    float win = step(0.86, hash12(wc + seed)) * step(0.3, wf.x) * step(wf.x, 0.75) * step(0.3, wf.y) * step(wf.y, 0.8);
    vec3 col = tint + palette(0.95) * win * 0.18;
    return vec4(col, cover * mix(0.85, 1.0, edge));
}

// --- Front towers ----------------------------------------------------------
struct Tower {
    float cx;     // centre x
    float hw;     // half width
    float top;    // roof y
    float level;  // 0..1
    float h;      // per-tower random
};

Tower tower(int i, int n, float A) {
    float slot = 2.0 * A / float(n);
    float fi = float(i);
    float h1 = hash11(fi * 13.1 + 1.0);
    float h2 = hash11(fi * 7.7 + 2.0);
    float h3 = hash11(fi * 3.3 + 3.0);
    float wf = 0.7 + 0.26 * h1;
    float cx = -A + (fi + 0.5) * slot + (h2 - 0.5) * slot * (1.0 - wf);
    float downtown = 1.0 - abs(fi - float(n - 1) * 0.5) / (float(n) * 0.5);
    float level = texelFetch(levels, ivec2(i, 0), 0).r;
    float base = 0.1 + 0.12 * h3 + 0.2 * downtown * downtown;
    float vary = 0.72 + 0.4 * hash11(fi * 9.4 + 5.0);
    float height = base + level * 0.62 * p_height * (0.65 + 0.35 * downtown) * vary;
    return Tower(cx, slot * wf * 0.5, STREET_Y + height, level, h1);
}

// Neon colour of a tower: alternates between the palette's two accents.
vec3 neonColor(float h) {
    return h < 0.5 ? palette(0.55) : palette(0.8);
}

// Front tower layer at p. `fine` = draw individual windows (off for the
// blurred street reflection). Returns premultiplied (rgb, coverage) and adds
// rooftop glow into `glow`.
vec4 towers(vec2 p, bool fine, inout vec3 glow) {
    float A = uAspect;
    int n = towerCount();
    float slot = 2.0 * A / float(n);
    int i = int(floor((p.x + A) / slot));
    vec4 res = vec4(0.0);
    float px = 2.0 / uResolution.y;
    for (int k = -1; k <= 1; k++) {
        int j = i + k;
        if (j < 0 || j >= n) {
            continue;
        }
        Tower t = tower(j, n, A);
        float dx = abs(p.x - t.cx);
        float hs = hash11(float(j) * 5.9 + 4.0);
        // Setback: the top 18 % is narrower on some towers.
        float setTop = t.top - (t.top - STREET_Y) * 0.18;
        float hwy = (hs > 0.55 && p.y > setTop) ? t.hw * 0.68 : t.hw;
        vec3 nc = neonColor(hash11(float(j) * 2.3 + 9.0));
        // Beats make the neon and the lit windows swell (eased, about +25 %).
        float flick = 1.0 + 0.3 * beatSwell();

        // Roof glow (outside the tower, above the roof).
        if (k == 0 && p.y > t.top && dx < hwy + 0.03) {
            float g = exp(-(p.y - t.top) / 0.025) * smoothstep(hwy + 0.03, hwy, dx);
            glow += nc * g * (0.25 + 0.7 * t.level) * flick;
        }
        // Antenna with a slow red beacon.
        if (hs < 0.25 && k == 0) {
            float ah = 0.06 + 0.06 * t.h;
            float ad = abs(p.x - t.cx);
            if (p.y > t.top && p.y < t.top + ah) {
                glow += palette(0.2) * 0.4 * smoothstep(px * 1.5, 0.0, ad);
            }
            float blink = 0.5 + 0.5 * sin(uTime * 2.0 + t.h * 20.0);
            float bd = length(p - vec2(t.cx, t.top + ah));
            glow += vec3(1.0, 0.15, 0.1) * blink * exp(-bd / 0.006) * 0.8;
        }

        if (dx > hwy + px || p.y > t.top + px || p.y < STREET_Y) {
            continue;
        }
        float cover = clamp((hwy - dx) / px + 0.5, 0.0, 1.0) * clamp((t.top - p.y) / px + 0.5, 0.0, 1.0);
        float ly = p.y - STREET_Y;
        // Facade: dark, a little lighter low down (street light) and on one side.
        vec3 col = palette(0.12) * (0.4 + 0.35 * exp(-ly * 4.0)) * (0.8 + 0.2 * sign(p.x - t.cx));
        // Neon spill from the rooftops down the facade edges.
        col += neonColor(hash11(float(j) * 2.3 + 9.0)) * 0.12 * exp(-(t.top - p.y) / 0.08) * smoothstep(0.4, 1.0, dx / max(hwy, 1e-3));

        // Windows.
        float lit = 0.15 + 0.6 * t.level;
        vec3 winCol = t.h < 0.6 ? palette(1.0) * vec3(1.0, 0.9, 0.75) : neonColor(t.h * 3.0);
        if (fine) {
            vec2 w = vec2((p.x - (t.cx - t.hw)) / 0.026, ly / 0.034);
            vec2 wc = floor(w);
            vec2 wf = fract(w);
            float wx = smoothstep(0.18, 0.18 + px / 0.026, wf.x) * smoothstep(0.78, 0.78 - px / 0.026, wf.x);
            float wy = smoothstep(0.25, 0.25 + px / 0.034, wf.y) * smoothstep(0.75, 0.75 - px / 0.034, wf.y);
            float slowT = floor(uTime * 0.07 + hash12(wc + float(j)) * 8.0);
            float on = step(hash12(wc * 1.7 + vec2(float(j) * 31.0, slowT)), lit);
            float bright = 0.45 + 0.55 * hash12(wc + 77.0);
            col += winCol * wx * wy * on * bright * 1.05 * flick;
        } else {
            col += winCol * lit * 0.3;
        }

        // Rooftop neon trim.
        float trim = exp(-max(t.top - p.y, 0.0) / (px * 1.2));
        col += nc * trim * (0.8 + 1.4 * t.level) * flick;

        // Vertical sign on some towers.
        if (hs > 0.45 && hs < 0.8) {
            float side = hash11(float(j) * 8.1) < 0.5 ? -1.0 : 1.0;
            float sx = t.cx + side * (t.hw - 0.018);
            float sTop = t.top - 0.04;
            float sBot = sTop - (0.12 + 0.14 * t.h);
            float sd = abs(p.x - sx);
            if (p.y < sTop && p.y > sBot && sd < 0.012) {
                float cell = floor((p.y - sBot) / 0.022);
                float glyph = step(0.35, hash12(vec2(cell, float(j))));
                float gy = fract((p.y - sBot) / 0.022);
                float stroke = smoothstep(0.15, 0.3, gy) * smoothstep(0.85, 0.7, gy) * smoothstep(0.012, 0.006, sd);
                vec3 sc = neonColor(hash11(float(j) * 4.4 + 1.0));
                col = mix(col, palette(0.05) * 0.3, 0.8) + sc * (0.35 + 1.1 * glyph * stroke) * flick;
            }
        }
        res = vec4(col * cover, cover) + res * (1.0 - cover);
    }
    return res;
}

// Everything above the street at p.
vec3 city(vec2 p, bool fine) {
    vec3 col = sky(p);
    float pan = 0.08 * sin(uMusicTime * 0.04);
    vec3 fogFar = mix(palette(0.22), palette(0.78), 0.25) * 0.35;
    vec4 far = backLayer(p + vec2(pan * 0.3, 0.0), 0.055, 0.08, 0.42, 3.0, fogFar);
    col = mix(col, far.rgb, far.a);
    vec3 fogMid = palette(0.15) * 0.4 + palette(0.78) * 0.04;
    vec4 mid = backLayer(p + vec2(pan * 0.6 + 7.0, 0.0), 0.09, 0.05, 0.3, 11.0, fogMid);
    col = mix(col, mid.rgb, mid.a);
    // Haze between the layers and the towers.
    col += palette(0.78) * 0.1 * exp(-(p.y - STREET_Y) * 4.0) + palette(0.55) * 0.03 * exp(-(p.y - STREET_Y) * 2.0);
    vec3 glow = vec3(0.0);
    vec4 tw = towers(p, fine, glow);
    col = col * (1.0 - tw.a) + tw.rgb + glow;
    return col;
}

// Falling rain: two layers of streaks. Motion follows the music's time, so
// loud passages pour and quiet ones drift.
float rain(vec2 p, float density) {
    float r = 0.0;
    float px = 2.0 / uResolution.y;
    for (int k = 0; k < 2; k++) {
        float fk = float(k);
        float sx = 26.0 + 22.0 * fk;
        vec2 q = vec2((p.x + p.y * 0.12) * sx, p.y * 1.6 + uMusicTime * (1.3 + 0.6 * fk));
        vec2 c = floor(q);
        vec2 f = fract(q);
        float h = hash12(c + fk * 17.0);
        if (h > density * 0.7) {
            continue;
        }
        float x0 = 0.2 + 0.6 * hash12(c + 3.0);
        float len = 0.25 + 0.3 * hash12(c + 5.0);
        float y0 = hash12(c + 9.0) * (1.0 - len);
        float wPx = px * sx * (0.7 + 0.5 * fk);      // ~1 px wide streaks
        float across = smoothstep(wPx, 0.0, abs(f.x - x0));
        float along = smoothstep(y0, y0 + len * 0.5, f.y) * smoothstep(y0 + len, y0 + len * 0.8, f.y);
        r += across * along * (0.45 + 0.55 * fk);
    }
    return r;
}

// Light trails of cars along the far kerb (they also reflect in the street).
vec3 traffic(vec2 p) {
    float px = 2.0 / uResolution.y;
    vec3 c = vec3(0.0);
    for (int lane = 0; lane < 2; lane++) {
        float fl = float(lane);
        float y = STREET_Y - 0.012 - 0.014 * fl;
        float d = abs(p.y - y);
        if (d > 0.03) {
            continue;
        }
        float dir = lane == 0 ? 1.0 : -1.0;
        float x = p.x * 6.0 - dir * uMusicTime * (1.5 + 0.5 * fl);
        float seg = floor(x);
        float on = step(0.6, hash11(seg + fl * 50.0));
        float fx = fract(x);
        float a0 = 0.3 * hash11(seg * 3.1 + fl);
        float a1 = a0 + 0.3 + 0.5 * hash11(seg * 5.7 + fl);
        float dash = smoothstep(a0, a0 + 0.15, fx) * smoothstep(min(a1, 1.0), a0 + 0.2, fx) * on;
        vec3 col = lane == 0 ? vec3(1.0, 0.92, 0.8) : vec3(1.0, 0.18, 0.12);
        c += col * dash * (exp(-d / (px * 0.8)) * 0.6 + exp(-d / 0.008) * 0.2);
    }
    return c;
}

void main() {
    vec2 p = centered();
    float energy = uEnergy * (1.0 - uSilence);
    float density = p_rain * (0.25 + 0.5 * energy);
    vec3 col;
    if (p.y >= STREET_Y) {
        col = city(p, true);
    } else {
        // Wet street: puddles mirror the city crisply, asphalt blurs and dims it.
        float depth = (STREET_Y - p.y) / (1.0 + STREET_Y);       // 0 at the kerb .. 1 at the bottom
        float puddle = smoothstep(0.0, 0.35, fbm(vec2(p.x * 2.5, p.y * 9.0) + 3.0, 2));
        float ripple = noise(vec2(p.x * 30.0, p.y * 90.0 + uMusicTime * 3.0)) * (0.002 + 0.01 * depth) * (0.4 + density);
        float stretch = mix(1.6, 1.0, puddle);
        vec2 mp = vec2(p.x + ripple, STREET_Y + (STREET_Y - p.y) * stretch);
        vec3 refl = city(mp, puddle > 0.5) + traffic(vec2(mp.x, 2.0 * STREET_Y - mp.y)) * 0.6;
        // Streaky wet sheen: reflections smear into vertical streaks.
        float streak = 0.6 + 0.4 * noise(vec2(p.x * 60.0, p.y * 2.5));
        float fres = mix(0.95, 0.35, depth);
        col = palette(0.05) * 0.15 + refl * fres * mix(0.8, 1.45, puddle) * streak;
        // Long coloured streaks under each tower: its rooftop neon and lit
        // windows smeared down the wet asphalt.
        {
            float A = uAspect;
            int n = towerCount();
            float slot = 2.0 * A / float(n);
            int i = clamp(int(floor((p.x + A) / slot)), 0, n - 1);
            Tower t = tower(i, n, A);
            float inside = smoothstep(t.hw, t.hw * 0.4, abs(p.x - t.cx));
            vec3 nc = neonColor(hash11(float(i) * 2.3 + 9.0));
            float sn = 0.5 + 0.5 * noise(vec2(p.x * 80.0, p.y * 2.0 + 5.0));
            col += nc * inside * sn * exp(-depth * 2.5) * (0.09 + 0.45 * t.level) * mix(0.6, 1.0, puddle) * (1.0 + 0.3 * beatSwell());
        }
        // Splashes: little rings spreading on the street.
        vec2 sq = vec2(p.x * 14.0, p.y * 40.0);
        vec2 sc = floor(sq);
        float sh = hash12(sc + 31.0);
        if (sh < density * 0.8) {
            float ph = fract(uMusicTime * 0.9 + sh * 7.0);
            vec2 sf = (fract(sq) - 0.5) * vec2(1.0, 0.35);
            float ring = smoothstep(0.04, 0.0, abs(length(sf) - ph * 0.45)) * (1.0 - ph);
            col += palette(0.9) * ring * 0.25;
        }
    }
    col += traffic(p);
    // Rain in front of everything, lit by the city.
    float r = rain(p, density);
    col += mix(palette(0.55), palette(0.95), 0.5) * r * 0.22;
    col *= mix(1.0, 0.7, uSilence);
    fragColor = vec4(col, 1.0);
}
