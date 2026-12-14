// Reaction Diffusion, composite. The chemical grid is upsampled with a
// smooth cubic B-spline filter (so contours stay round at any output size)
// and lit as a living reef: chemical B is the coral's height, its slopes
// catch a slow light (embossed relief), its edges glow like bioluminescence
// and fresh growth burns brighter than old. Treble adds glints, and each
// beat sends a soft ring of light out from the seed it planted.
#include "rd.glsl"

// Cubic B-spline sample from 4 bilinear taps.
vec4 sampleCubic(vec2 uv) {
    vec2 size = vec2(textureSize(rd, 0));
    vec2 st = uv * size - 0.5;
    vec2 i = floor(st);
    vec2 f = st - i;
    vec2 f2 = f * f;
    vec2 f3 = f2 * f;
    vec2 w0 = (1.0 - 3.0 * f + 3.0 * f2 - f3) / 6.0;
    vec2 w1 = (4.0 - 6.0 * f2 + 3.0 * f3) / 6.0;
    vec2 w2 = (1.0 + 3.0 * f + 3.0 * f2 - 3.0 * f3) / 6.0;
    vec2 w3 = f3 / 6.0;
    vec2 g0 = w0 + w1;
    vec2 g1 = w2 + w3;
    vec2 h0 = (i - 0.5 + w1 / g0) / size;
    vec2 h1 = (i + 1.5 + w3 / g1) / size;
    vec4 a = texture(rd, vec2(h0.x, h0.y));
    vec4 b = texture(rd, vec2(h1.x, h0.y));
    vec4 c = texture(rd, vec2(h0.x, h1.y));
    vec4 d = texture(rd, vec2(h1.x, h1.y));
    return g0.y * (g0.x * a + g1.x * b) + g1.y * (g0.x * c + g1.x * d);
}

float height(float b) {
    return smoothstep(0.08, 0.36, b);
}

void main() {
    vec2 g = gridUv(vUv, uAspect);
    vec4 s = sampleCubic(g);
    vec2 texel = 1.0 / vec2(textureSize(rd, 0));
    float h = height(s.g);
    float hx = height(sampleCubic(g + vec2(texel.x, 0.0)).g);
    float hy = height(sampleCubic(g + vec2(0.0, texel.y)).g);
    float alive = 1.0 - uSilence;
    float t = uMusicTime;

    // Medium: the palette's deepest tone, a little lighter towards the top.
    vec3 deep = palette(0.04);
    vec3 col = deep * (0.6 + 0.5 * vUv.y);

    // Relief lighting.
    vec3 n = normalize(vec3(-(hx - h), -(hy - h), 0.35 / max(p_relief, 0.05)));
    vec3 l = normalize(vec3(cos(0.05 * t + 0.6), sin(0.05 * t + 0.6), 0.9));
    float diff = mix(1.0, 0.45 + 0.75 * max(dot(n, l), 0.0), p_relief);
    float spec = pow(max(dot(n, normalize(l + vec3(0.0, 0.0, 1.0))), 0.0), 40.0) * p_relief;

    // Coral body: old growth takes the palette's middle tones, fresh growth
    // its bright end. The light swells with the music's energy.
    // B runs through the whole palette (deep medium -> mid-tone coral ->
    // bright fresh tips), so the frame always shows structure.
    float fresh = clamp((s.g - s.b) * 5.0, 0.0, 1.0);
    float glow = 0.38 + 0.5 * uEnergy;
    float v = smoothstep(0.02, 0.38, s.g);
    vec3 body = palette(0.06 + 0.6 * v + 0.3 * fresh) * diff * glow;
    col = mix(col, body, 0.25 + 0.75 * h);

    // Bioluminescent edge on the contour where the coral meets the medium.
    float e = (s.g - 0.16) / 0.06;
    float rim = exp(-e * e);
    col += palette(0.8 + 0.18 * fresh) * rim * (0.15 + 0.35 * uMid + 0.6 * fresh) * mix(0.4, 1.0, alive);

    // Glints, livelier with the treble.
    col += mix(vec3(1.0), palette(0.95), 0.3) * spec * h * (0.2 + 1.0 * uTreble);

    // Beat wave: a soft ring of light spreading from the newest seed across
    // the whole reef, catching the coral's rims as it passes, eased out.
    vec2 pg = (g - seedPos(uBeatCount)) * vec2(GRID_ASPECT, 1.0);
    float x = 1.0 - sqrt(clamp(uBeat, 0.0, 1.0));
    float ringR = 0.05 + 0.6 * easeOutCubic(x);
    float dr = (length(pg) - ringR) / (0.05 + 0.08 * x);
    float ring = exp(-dr * dr) * uBeat * alive;
    col += palette(0.75) * ring * (0.12 + 0.5 * rim + 0.25 * h);

    col *= mix(1.0, 0.65, uSilence);
    fragColor = vec4(col, 1.0);
}
