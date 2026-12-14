// Magnetosphere composite: deep backdrop, soft-saturated trails and a glow
// at each pole.
#include "magneto.glsl"

void main() {
    vec2 uv = gl_FragCoord.xy / uResolution;
    vec2 s = centered();
    float T = magTime();

    vec3 col = mix(palette(0.02), palette(0.12), 0.35 * (1.0 - length(s) * 0.5));
    vec3 tr = texture(trail, uv).rgb;
    // Soft saturation keeps dense knots from clipping to flat white.
    col += 1.4 * tr / (1.0 + 0.8 * luma(tr));

    // Pole glows.
    for (int k = 0; k < MAG_POLES; k++) {
        vec3 pp = magProject(magPole(k, T), T);
        vec2 d = s - vec2(pp.x * uAspect, pp.y);
        float r = (0.012 + 0.02 * magBand(k)) * clamp(3.1 / pp.z, 0.6, 1.6);
        float g = glowFalloff(length(d), r) * (0.25 + 0.6 * magBand(k) + 0.4 * uBeat);
        col += mix(palette(0.32 + 0.6 * (float(k) + 0.4) / float(MAG_POLES)), vec3(1.0), 0.4) * g * 0.6 * mix(1.0, 0.4, uSilence);
    }
    fragColor = vec4(col, 1.0);
}
