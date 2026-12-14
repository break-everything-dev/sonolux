// Magnetosphere composite: deep backdrop, soft-saturated trails and a glow
// at each pole.
#include "magneto.glsl"

void main() {
    vec2 uv = gl_FragCoord.xy / uResolution;
    vec2 s = centered();
    float T = magTime();

    // Near-black space, so the streaks glow against it.
    vec3 col = palette(0.0) * 0.3 * (1.0 - 0.3 * length(s) / uAspect);
    vec3 tr = texture(trail, uv).rgb;
    // Tone-map the accumulated light: dense knots saturate smoothly instead
    // of fogging into flat blobs, thin streaks stay crisp.
    col += 1.5 * tr / (1.0 + 1.2 * luma(tr));

    // Pole glows.
    for (int k = 0; k < MAG_POLES; k++) {
        vec3 pp = magProject(magPole(k, T), T);
        vec2 d = s - vec2(pp.x * uAspect, pp.y);
        float r = (0.012 + 0.02 * magBand(k)) * clamp(3.5 / pp.z, 0.6, 1.6);
        float g = glowFalloff(length(d), r) * (0.25 + 0.6 * magBand(k) + 0.4 * magSwell());
        col += mix(palette(0.32 + 0.6 * (float(k) + 0.4) / float(MAG_POLES)), vec3(1.0), 0.4) * g * 0.6 * mix(1.0, 0.4, uSilence);
    }
    fragColor = vec4(col, 1.0);
}
