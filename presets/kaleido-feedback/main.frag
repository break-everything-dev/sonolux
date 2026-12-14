// Kaleido Feedback, composite. The tunnel buffer, with the current burst
// drawn on top at full resolution so the newest shapes stay crisp, over a
// faint, slowly colour-shifting glow. Highlights roll off on the brightest
// channel so stacked colours stay saturated instead of turning white.
#include "kaleido.glsl"

void main() {
    vec2 p = centered(vUv);
    float n = mirrorCount();
    vec3 light = texture(tunnel, vUv).rgb;
    vec3 b = 0.8 * burst(kaleido(p, n), max(0.003, 0.9 / uResolution.y), 0.0);
    light = mix(light, b, smoothstep(-0.04, 0.04, luma(b) - luma(light)));

    float m = max(max(light.r, light.g), light.b);
    float mapped = 1.0 - exp(-m * 1.25);
    vec3 col = light * (mapped / max(m, 1e-4)) * 1.08;
    col = mix(col, vec3(mapped), smoothstep(1.5, 5.0, m) * 0.3);

    // Faint glow behind the tunnel, brightest in the middle.
    vec3 tint = palette(fract(0.015 * uTime + 0.5));
    tint *= 0.16 / max(luma(tint), 0.01);
    col += tint * (1.0 - smoothstep(0.0, 1.6, length(p))) * mix(1.0, 0.6, uSilence);
    fragColor = vec4(col, 1.0);
}
