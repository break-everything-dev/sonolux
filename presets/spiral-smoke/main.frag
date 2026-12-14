// Spiral Smoke, composite. Smoke density sets brightness and its heat sets
// the colour (cool smoke takes the palette's deep tones, hot smoke its bright
// ones), then the waveform ribbon is drawn crisp on top with a white-hot
// core and a soft halo.
#include "spiral.glsl"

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
