// Spiral Smoke, composite. Smoke density sets brightness and its heat sets
// the colour (cool smoke takes the palette's deep tones, hot smoke its bright
// ones), then the waveform ribbon is drawn crisp on top with a white-hot
// core and a soft halo.
#include "spiral.glsl"

// The ambient layer: a faint spiralling haze with drifting embers, always
// there (dimmer in silence), so quiet passages are never black. In
// log-polar space the smoke's spiral flow is a plain translation, so a grid
// of cells there streams outwards along spiral arms.
vec3 ambient(vec2 p) {
    float r = max(length(p), 1e-3);
    float a = atan(p.y, p.x);
    float t = uMusicTime;
    float lr = log(r);
    float px = uResolution.y / 540.0;

    // Haze: slow swirling noise, brightest in a broad ring.
    vec2 hp = rot(0.04 * t + 1.2 * p_twist * lr) * p * 1.8 + vec2(0.0, -0.03 * t);
    float h = smoothstep(-0.1, 0.6, fbm(hp, 3));
    vec3 haze = palette(0.3);
    haze *= 0.14 / max(luma(haze), 0.01);
    vec3 col = haze * h * smoothstep(0.05, 0.4, r) * (1.0 - smoothstep(0.6, 1.8, r));

    // Embers in two layers of spiral cells.
    for (int i = 0; i < 2; i++) {
        float fi = float(i);
        float n = 14.0 + 6.0 * fi;
        vec2 g = vec2(lr * 6.0 - t * (0.22 + 0.08 * fi),
                      a / TAU * n + lr * 1.5 * p_twist + 0.04 * t);
        vec2 c = floor(g);
        c.y = mod(c.y, n);
        vec2 hc = hash22(c + 17.0 * fi);
        if (hc.x > 0.4) {
            continue;
        }
        vec2 f = fract(g) - 0.5 - 0.5 * (hash22(c + 3.0 + fi) - 0.5);
        vec2 dpx = vec2(f.x * r / 6.0, f.y * r * TAU / n) * 0.5 * uResolution.y;
        float rad = (1.0 + 1.6 * hc.y) * px + 0.5;
        float flick = 0.6 + 0.4 * sin(uTime * (1.5 + 3.0 * hc.y) + hc.x * 40.0);
        float glow = exp(-dot(dpx, dpx) / (rad * rad)) + 0.15 * exp(-dot(dpx, dpx) / (9.0 * rad * rad));
        col += palette(0.55 + 0.35 * hc.y) * glow * flick * 0.9;
    }
    return col * smoothstep(0.04, 0.2, r) * mix(1.0, 0.55, uSilence);
}

void main() {
    vec2 p = centered(vUv);
    vec2 s = texture(smoke, vUv).rg;
    float density = s.r;
    float heat = s.g / max(s.r, 1e-3);

    float level = 1.0 - exp(-density * 1.8);
    float tc = clamp(0.1 + 0.4 * level + 0.5 * clamp(heat, 0.0, 1.0), 0.0, 1.0);
    // Thin smoke falls off steeply so the arms stand out against dark gaps.
    vec3 col = palette(tc) * pow(level, 1.7) * 1.25;

    // Faint warm backdrop so the darkest smoke still has a colour.
    vec3 deep = palette(0.12);
    deep *= 0.02 / max(luma(deep), 0.01);
    col += deep * (1.3 - 0.7 * length(p));
    col += ambient(p) * (1.0 - smoothstep(0.05, 0.5, luma(col)));

    // The ribbons, crisp at full resolution.
    float level2 = (0.35 + 0.65 * uEnergy) * mix(0.3, 1.0, 1.0 - uSilence);
    for (int c = 0; c < 2; c++) {
        float along;
        float d = abs(ribbonDist(ribbonSpace(p, c), c, along));
        float w = max(ribbonWidth(along), 1.0 / uResolution.y);
        float core = 1.0 - smoothstep(0.35 * w, 0.35 * w + 1.5 / uResolution.y, d);
        float halo = glowFalloff(d, w * 1.5) * smoothstep(12.0 * w, 0.0, d);
        vec3 ribbonCol = palette(clamp(0.7 + 0.25 * sin(along * PI * 2.0 + 0.1 * uTime + float(c)), 0.0, 1.0));
        col += ribbonCol * halo * 0.55 * level2;
        col = mix(col, mix(ribbonCol, vec3(1.0), 0.6) * 1.3, core * level2);
    }
    fragColor = vec4(col, 1.0);
}
