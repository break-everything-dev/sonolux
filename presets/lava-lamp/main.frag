// Lava lamp: chrome base and cap, a tapered glass of glowing liquid, and
// glossy wax metaballs lit from below by the bulb. Opaque modes add a dim
// room (warm wall glow, reflective table); over a transparent desktop only
// the lamp and its glow are drawn. With "Lamp" off the wax floats freely.
#include "lava.glsl"

const float TABLE_Y = -0.82;
const float BASE_TOP = GLASS_Y0;
const float CAP_Y0 = GLASS_Y1;
const float CAP_Y1 = 0.79;

float baseW(float y) {
    return mix(0.3, 0.19, clamp((y - TABLE_Y) / (BASE_TOP - TABLE_Y), 0.0, 1.0));
}

float capW(float y) {
    float t = clamp((y - CAP_Y0) / (CAP_Y1 - CAP_Y0), 0.0, 1.0);
    return mix(0.118, 0.07, t) * sqrt(max(1.0 - pow(max(t - 0.75, 0.0) / 0.25, 2.0), 0.0) * 0.6 + 0.4 * step(t, 0.999));
}

// Metaball field of the wax at p: (f, df/dx, df/dy). Wax is where f > 1.
vec3 waxField(vec2 p, float wob) {
    float f = 0.0;
    vec2 g = vec2(0.0);
    int n = min(p_blobs, MAX_BLOBS);
    float T = uMusicTime;
    for (int i = 0; i < MAX_BLOBS; i++) {
        if (i >= n) {
            break;
        }
        vec4 s = texelFetch(wax, ivec2(i, 0), 0);
        float r = blobRadius(i);
        // Fast-moving blobs stretch tall and thin.
        float st = 1.0 + clamp(abs(s.z) * 4.0, 0.0, 0.9);
        vec2 q = p - s.xy;
        q *= vec2(1.0 + 0.25 * (st - 1.0), 1.0 / st);
        // Mids make the blobs wobble.
        float ang = atan(q.y, q.x);
        float rr = r * (1.0 + wob * sin(3.0 * ang + T * 1.7 + float(i) * 2.1)
                            + 0.3 * wob * sin(5.0 * ang - T * 1.3 + float(i)));
        float d2 = dot(q, q) + 1e-5;
        float k = rr * rr / d2;
        f += k;
        g += -2.0 * k / d2 * q * vec2(1.0 + 0.25 * (st - 1.0), 1.0 / st);
    }
    if (p_vessel) {
        // The molten pool on the bottom of the glass.
        float pool = 1.3 * exp(-(p.y - GLASS_Y0) / 0.04);
        f += pool;
        g.y -= pool / 0.04;
    }
    return vec3(f, g);
}

// Shaded wax (rgb) and coverage (a) at p.
vec4 shadeWax(vec2 p, float px) {
    float mids = clamp(0.6 * uMid + 0.4 * uLowMid, 0.0, 1.0) * (1.0 - uSilence);
    vec3 fg = waxField(p, 0.012 + 0.08 * mids);
    float f = fg.x;
    float gl = max(length(fg.yz), 1e-4);
    float sdf = (1.0 - f) / gl;
    float cover = clamp(0.5 - sdf / px, 0.0, 1.0);
    if (cover <= 0.0) {
        return vec4(0.0);
    }
    // Puffy height profile -> normal.
    float h = sqrt(clamp(1.0 - 1.0 / max(f, 1.0), 0.0, 1.0));
    vec2 gh = fg.yz / (max(f * f, 1e-3) * max(2.0 * h, 0.08));
    vec3 n = normalize(vec3(-gh * 0.045, 1.0));

    float y0 = waxY0();
    float lowness = exp(-(p.y - y0) * (p_vessel ? 1.6 : 0.6));
    vec3 Lb = normalize(vec3(0.0, -0.75, 0.66));      // the bulb, below
    vec3 Lk = normalize(vec3(-0.55, 0.6, 0.58));      // room light, top left
    float diff = max(dot(n, Lb), 0.0) * lowness;
    float sss = lowness * (0.4 + 0.6 * h);
    float spec = pow(max(dot(reflect(vec3(0.0, 0.0, -1.0), n), Lk), 0.0), 28.0);
    float rim = pow(1.0 - n.z, 2.0);

    vec4 env = texelFetch(wax, ivec2(ENV_TEXEL, 0), 0);
    float bulb = 1.0 + 0.25 * beatSwell();
    float key = max(dot(n, Lk), 0.0);
    // Deep red in shadow, orange where lit, near-yellow where the bulb
    // shines through the thin underside.
    vec3 col = mix(palette(0.4) * 0.6, palette(0.58), clamp(0.35 * key + 0.8 * diff * bulb, 0.0, 1.0));
    col += palette(0.74) * 0.5 * sss * h;
    col += palette(0.82) * rim * 0.4 * (0.3 + lowness);
    // The bass makes the wax glow hotter (about +30 %).
    col *= 0.9 + 0.4 * env.x;
    col += vec3(1.0, 0.95, 0.88) * spec * 0.75;
    return vec4(col, cover);
}

// Chrome surface of revolution (base and cap): u = -1..1 across the width.
vec3 chrome(float u, float y, float warm) {
    float nz = sqrt(max(1.0 - u * u, 0.0));
    // Studio-ish environment: a cool window on the left, warm lamp light on
    // the right, dark room elsewhere.
    float win = exp(-pow((u + 0.5) / 0.12, 2.0));
    float soft = exp(-pow((u - 0.62) / 0.22, 2.0));
    float brushed = 0.92 + 0.08 * noise(vec2(y * 240.0, 0.5));
    vec3 c = vec3(0.07, 0.065, 0.07) * (0.4 + nz);
    c += vec3(0.75, 0.78, 0.85) * win * 0.9;
    c += palette(0.65) * soft * (0.35 + 0.6 * warm);
    c += palette(0.5) * 0.12 * nz;
    return c * brushed;
}

// The whole lamp at p: rgb (premultiplied) and coverage.
vec4 lamp(vec2 p, float px) {
    float y = p.y;
    float ax = abs(p.x);
    vec4 env = texelFetch(wax, ivec2(ENV_TEXEL, 0), 0);
    float warm = 0.5 + 0.5 * clamp(env.x + 0.5 * env.y, 0.0, 1.0);

    // Base.
    if (y >= TABLE_Y && y < BASE_TOP) {
        float w = baseW(y);
        float cov = clamp((w - ax) / px + 0.5, 0.0, 1.0);
        if (cov <= 0.0) {
            return vec4(0.0);
        }
        vec3 c = chrome(p.x / w, y, warm);
        // Warm light spilling onto the base's top edge from the glass.
        c += palette(0.7) * 0.5 * exp(-(BASE_TOP - y) / 0.03);
        return vec4(c * cov, cov);
    }
    // Cap.
    if (y >= CAP_Y0 && y < CAP_Y1 + 0.01) {
        float w = capW(y);
        float cov = clamp((w - ax) / px + 0.5, 0.0, 1.0) * clamp((CAP_Y1 - y) / px + 0.5, 0.0, 1.0);
        if (cov <= 0.0) {
            return vec4(0.0);
        }
        vec3 c = chrome(p.x / max(w, 1e-3), y, warm) * 0.9;
        c += palette(0.7) * 0.3 * exp(-(y - CAP_Y0) / 0.025);
        return vec4(c * cov, cov);
    }
    // Glass.
    if (y >= GLASS_Y0 && y < GLASS_Y1) {
        float w = glassW(y);
        float wo = w + 0.012;
        float cov = clamp((wo - ax) / px + 0.5, 0.0, 1.0);
        if (cov <= 0.0) {
            return vec4(0.0);
        }
        float u = clamp(p.x / wo, -1.0, 1.0);
        // Liquid: lit by the bulb from below.
        float lowness = exp(-(y - GLASS_Y0) * 2.2);
        vec4 env = texelFetch(wax, ivec2(ENV_TEXEL, 0), 0);
        float lit = 0.2 + 0.6 * clamp(env.y + 0.5 * env.x, 0.0, 1.0);
        vec3 c = palette(0.22) * 0.35 + palette(0.7) * lit * lowness * (1.0 + 0.25 * beatSwell());
        c *= 0.8 + 0.2 * (1.0 - u * u);
        // Glitter catching the light (treble).
        if (p_glitter > 0.0) {
            vec2 gq = vec2(p.x, y + uTime * 0.01) * 70.0;
            vec2 gc = floor(gq);
            vec2 gh = hash22(gc);
            float gd = length(gq - gc - 0.2 - 0.6 * gh);
            float tw = pow(0.5 + 0.5 * sin(uTime * (2.0 + 5.0 * gh.x) + gh.y * 30.0), 8.0);
            c += palette(0.9) * smoothstep(0.18, 0.0, gd) * step(0.8, hash12(gc + 5.0))
                 * tw * p_glitter * (0.15 + 1.6 * uTreble);
        }
        // Wax, slightly magnified towards the edges by the curved glass.
        vec2 wp = vec2(p.x * (1.0 - 0.1 * u * u), y);
        vec4 wx = shadeWax(wp, px);
        c = mix(c, wx.rgb, wx.a);
        // Glass: edge darkening, two vertical highlights.
        c *= 0.7 + 0.3 * smoothstep(1.0, 0.75, abs(u));
        c += vec3(1.0, 0.97, 0.94) * 0.32 * exp(-pow((u + 0.62) / 0.06, 2.0));
        c += vec3(1.0) * 0.12 * exp(-pow((u - 0.78) / 0.05, 2.0));
        c += palette(0.8) * 0.15 * smoothstep(0.85, 1.0, abs(u));
        return vec4(c * cov, cov);
    }
    return vec4(0.0);
}

void main() {
    vec2 p = centered();
    float px = 2.0 / uResolution.y;
    bool transparent = uTransparent > 0.5;
    float rest = mix(1.0, 0.7, uSilence);

    if (!p_vessel) {
        // Free-floating wax over the whole surface.
        vec4 wx = shadeWax(p, px);
        vec3 bg = transparent ? vec3(0.0) : palette(0.08) * 0.5 * (1.0 - 0.4 * length(p) / uAspect);
        float a = transparent ? wx.a : 1.0;
        vec3 c = transparent ? wx.rgb * wx.a : mix(bg, wx.rgb, wx.a);
        fragColor = vec4(c * rest, a);
        return;
    }

    vec4 L = lamp(p, px);
    // Warm glow around the glass.
    vec2 gc = vec2(0.0, -0.05);
    float gd = length((p - gc) * vec2(1.0, 0.55));
    vec4 env = texelFetch(wax, ivec2(ENV_TEXEL, 0), 0);
    // Busy mids (drops) push the light further than a groove does.
    float drive = clamp(0.5 * env.x + 0.7 * env.y + 0.9 * env.z, 0.0, 1.3);
    // Halo: dim in quiet passages, warm and wide when loud; beats pulse it
    // (eased, about +30 %).
    float glowAmt = (0.16 + 0.75 * drive) * (1.0 + 0.3 * beatSwell()) * rest;
    // The glow ends at a finite distance, so a transparent layer leaves the
    // rest of the desktop untouched (alpha exactly 0).
    vec3 glow = palette(0.62) * glowAmt * (0.45 * exp(-gd * 3.2) + 0.12 * exp(-gd * 1.1)) * smoothstep(1.25, 0.55, gd);

    if (transparent) {
        float ga = clamp(max(glow.r, max(glow.g, glow.b)), 0.0, 1.0);
        vec3 c = L.rgb + glow * (1.0 - L.a);
        fragColor = vec4(c, max(L.a, ga));
        return;
    }

    // Room: a dark plaster wall washed by the lamp's light (wider and
    // warmer when the music is loud), a glossy table that reflects it.
    float plaster = 1.0 + 0.05 * noise(p * 24.0) + 0.03 * noise(p * 80.0);
    float wd = length((p - vec2(0.0, 0.05)) * vec2(0.55, 0.8));
    vec3 wash = palette(0.6) * glowAmt * (0.15 * exp(-wd * 1.4) + 0.05) * plaster;
    vec3 wall = (palette(0.05) * 0.35 + wash) * plaster + glow;
    vec3 col = wall;
    if (p.y < TABLE_Y) {
        float depth = (TABLE_Y - p.y) / (1.0 + TABLE_Y);
        vec2 mp = vec2(p.x, 2.0 * TABLE_Y - p.y);
        vec4 R = lamp(mp, px * 1.5);
        vec3 table = palette(0.1) * 0.3 * (1.0 - 0.5 * depth) + glow * 0.4 + wash * 0.6;
        col = table + R.rgb * 0.35 * (1.0 - depth);
        // Soft contact shadow under the base.
        col *= 1.0 - 0.5 * exp(-pow(p.x / 0.4, 2.0)) * exp(-(TABLE_Y - p.y) / 0.03);
    }
    col = col * (1.0 - L.a) + L.rgb;
    fragColor = vec4(col * rest, 1.0);
}
