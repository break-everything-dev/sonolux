// Field lines composite: deep backdrop, soft-saturated trails and a glow
// at each pole. A kick flares the bass pole (the others a little), a note
// flares the pole for its pitch (brighter on a riser's knot), and a riser
// heats them all.
#include "field.glsl"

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
    float kick = magEnv(magMusic(FL_KICK), 0.12);
    float wind = magWind();
    float spread = magSpread();
    float punch = magPunch();
    for (int k = 0; k < MAG_POLES; k++) {
        vec3 pp = magProjectAt(magPoleAt(k, T, spread), T, punch);
        vec2 d = s - vec2(pp.x * uAspect, pp.y);
        float note = magEnv(magMusic(FL_BELL + k), 0.18);
        float kf = kick * (k == 0 ? 1.0 : 0.35);
        float r = (0.012 + 0.02 * magBand(k)) * clamp(3.5 / pp.z, 0.6, 1.6) * (1.0 + 2.0 * note + 2.0 * kf + 0.5 * wind);
        float g = glowFalloff(length(d), r) * (0.25 + 0.6 * magBand(k) + 1.2 * (1.0 + wind) * note + 1.0 * kf + 0.4 * wind);
        vec3 pc = mix(palette(0.32 + 0.6 * (float(k) + 0.4) / float(MAG_POLES)), vec3(1.0), 0.4 + 0.3 * note);
        col += pc * g * 0.6 * mix(1.0, 0.4, uSilence);
    }
    fragColor = vec4(col, 1.0);
}
