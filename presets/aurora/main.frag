// Aurora composite: night sky, stars, mountains and a lake that reflects
// the lights (opaque modes), or the lights alone over a transparent desktop.
#include "aurora.glsl"

// Ridged 1D fractal noise, 0..1, sharp peaks.
float ridged(float x, int octaves) {
    float h = 0.0;
    float a = 0.5;
    float norm = 0.0;
    for (int i = 0; i < 5; i++) {
        if (i >= octaves) {
            break;
        }
        float n = 1.0 - abs(vnoise1(x + 17.0 * float(i)) * 2.0 - 1.0);
        h += a * n * n;
        norm += a;
        a *= 0.5;
        x *= 2.13;
    }
    return h / norm;
}

// Two mountain ridges: heights above the horizon in centred units. The near
// range rises at the sides and leaves the middle open for the lights.
float ridgeFar(float x) {
    return 0.015 + 0.09 * ridged(x * 2.4 + 3.0, 4) * (0.6 + 0.4 * smoothstep(-0.5, 1.2, x));
}

float ridgeNear(float x) {
    float frame = 0.035 + 0.34 * smoothstep(0.1, -1.7, x) + 0.2 * smoothstep(0.6, 1.8, x);
    return frame * (0.45 + 0.55 * ridged(x * 1.9 + 41.0, 5)) - 0.01;
}

// Night sky gradient above the horizon (t = 0 at the horizon .. 1 at the top).
vec3 skyColor(float t) {
    vec3 top = palette(0.0) * 0.8;
    vec3 low = mix(palette(0.0), palette(0.25), 0.45);
    vec3 c = mix(low, top, pow(clamp(t, 0.0, 1.0), 0.55));
    return c;
}

// Light scattered low in the sky by the aurora above (a wide horizontal
// blur of the lights buffer) so the mountains stand out as silhouettes.
vec3 airglow(vec2 uv, float t, Env e) {
    float y = clamp(uv.y + 0.18, 0.0, 1.0);
    vec3 g = texture(lights, vec2(uv.x - 0.08, y)).rgb
           + texture(lights, vec2(uv.x, y)).rgb
           + texture(lights, vec2(uv.x + 0.08, y)).rgb;
    float fall = exp(-max(t, 0.0) * 4.0);
    return (g * 0.08 + palette(0.6) * 0.03 * (0.4 + e.mids)) * fall;
}

// Stars on a jittered grid; treble makes them twinkle more.
vec3 stars(vec2 p, float px) {
    vec3 c = vec3(0.0);
    for (int layer = 0; layer < 2; layer++) {
        float scale = layer == 0 ? 34.0 : 13.0;
        vec2 q = p * scale;
        vec2 cell = floor(q);
        vec2 h = hash22(cell + float(layer) * 91.0);
        vec2 pos = cell + 0.15 + 0.7 * h;
        float d = length(q - pos) / scale;
        float hb = hash12(cell * 1.7 + 3.0 + float(layer));
        float b = smoothstep(0.55, 1.0, hb) * pow(hb, layer == 0 ? 6.0 : 3.0);
        float tw = 0.75 + 0.25 * sin(uTime * (1.5 + 3.0 * h.x) + h.y * TAU) * (0.3 + 1.2 * uTreble);
        float r = px * (layer == 0 ? 0.6 : 0.9);
        float star = exp(-d * d / (r * r));
        c += mix(vec3(0.75, 0.85, 1.0), palette(0.9), 0.25 * h.x) * star * b * tw * (layer == 0 ? 0.8 : 1.6);
    }
    return c;
}

void main() {
    vec2 uv = vUv;
    vec2 p = centered(uv);
    float px = 2.0 / uResolution.y;
    float H = horizonY();
    vec3 L = texture(lights, uv).rgb;

    if (uTransparent > 0.5) {
        // Lights only: alpha follows brightness so the curtains stay soft.
        float a = clamp(max(L.r, max(L.g, L.b)) * 1.15, 0.0, 1.0);
        a = a * a * (3.0 - 2.0 * a);
        fragColor = vec4(L, a);
        return;
    }

    Env e = readEnv();
    float T = uMusicTime * p_speed;
    float t = (p.y - H) / (1.0 - H);
    vec3 col;

    if (p.y >= H || !p_scenery) {
        col = skyColor(t);
        // Faint glow of the lights low in the sky.
        col += airglow(uv, t, e);
        col += stars(p, px) * smoothstep(0.0, 0.25, t);
        col += L;
        if (p_scenery) {
            float yf = H + ridgeFar(p.x);
            float yn = H + ridgeNear(p.x);
            // Far ridge: hazy, a little lit by the lights.
            float far = 1.0 - smoothstep(yf - px, yf + px, p.y);
            vec3 farCol = mix(skyColor(0.05), palette(0.0) * 0.5, 0.55) + L * 0.08;
            col = mix(col, farCol, far);
            // Near ridge: almost black, with a thin rim lit by the aurora.
            float near = 1.0 - smoothstep(yn - px, yn + px, p.y);
            vec3 glow = texture(lights, vec2(uv.x, uv.y + 0.12)).rgb;
            float rim = exp(-max(yn - p.y, 0.0) / (3.0 * px)) * near;
            vec3 nearCol = palette(0.0) * 0.35 + glow * rim * 0.35;
            col = mix(col, nearCol, near);
        }
    } else {
        // Lake: a darker, rippled mirror image of everything above.
        float depth = (H - p.y) / (1.0 + H);           // 0 at the shore .. 1 at the bottom
        vec2 rq = vec2(p.x * 3.0, (H - p.y) * 55.0 / (0.15 + depth));
        float ripple = noise(vec2(rq.x, rq.y + T * 0.6)) * (0.003 + 0.02 * depth) * (0.6 + 0.8 * e.bass);
        vec2 mp = vec2(p.x + ripple, 2.0 * H - p.y + ripple * 0.5);
        vec2 muv = vec2(mp.x / uAspect, mp.y) * 0.5 + 0.5;
        float mt = (mp.y - H) / (1.0 - H);
        vec3 refl = skyColor(mt) + airglow(muv, mt, e) + texture(lights, muv).rgb;
        refl += stars(mp, px) * 0.5 * smoothstep(0.0, 0.25, mt);
        float yf = H + ridgeFar(mp.x);
        float yn = H + ridgeNear(mp.x);
        float farM = 1.0 - smoothstep(yf - px, yf + px, mp.y);
        refl = mix(refl, mix(skyColor(0.05), palette(0.0) * 0.5, 0.55), farM);
        float nearM = 1.0 - smoothstep(yn - px, yn + px, mp.y);
        refl = mix(refl, palette(0.0) * 0.3, nearM);
        // Water reflects more at grazing angles (near the shore).
        float fres = mix(0.55, 0.28, smoothstep(0.0, 1.0, depth));
        col = refl * fres + palette(0.0) * 0.15;
        // A thin bright shoreline where the lights touch the water.
        col += L * 0.0;
    }
    fragColor = vec4(col, 1.0);
}
