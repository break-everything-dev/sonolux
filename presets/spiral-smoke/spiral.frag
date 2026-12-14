// Spiral Smoke, feedback pass. Last frame's smoke is turned (more near the
// centre than at the edges, which winds it into spiral arms), zoomed
// outwards, roughened by a little turbulence and faded. Beats add an eased
// outward punch. Fresh smoke comes off the waveform ribbon (hot), and the
// treble sheds embers along it that spiral away as sparks.
#include "spiral.glsl"

void main() {
    float dt = frameScale();
    float t = uMusicTime;
    float alive = 1.0 - uSilence;
    vec2 p = centered(vUv);
    float r = length(p);

    // --- Spiral the old smoke ----------------------------------------------
    // Differential rotation: fast in the middle, slow outside. Mids spin it.
    float spin = -p_twist * (0.002 + 0.006 * uMid) * (0.5 + 0.2 / (0.3 + r)) * dt;
    float zoom = p_zoom * (0.007 + 0.012 * uEnergy + 0.03 * uBeat * alive) * dt;
    vec2 q = rot(spin) * p * (1.0 - zoom);
    // Turbulence grows away from the centre, so the arms start clean and
    // break into wisps as they travel outwards.
    q += (0.0008 + 0.003 * smoothstep(0.2, 0.9, r)) * dt * curl(p * 2.5 + vec2(0.07 * t, -0.05 * t));
    vec2 uv = toUv(q);
    vec2 px = 0.7 / uResolution;
    vec2 prev = 0.9 * texture(smoke, uv).rg
        + 0.025 * (texture(smoke, uv + vec2(px.x, px.y)).rg + texture(smoke, uv - vec2(px.x, px.y)).rg
            + texture(smoke, uv + vec2(px.x, -px.y)).rg + texture(smoke, uv - vec2(px.x, -px.y)).rg);
    float halfLife = mix(0.2, 1.8, p_trails * p_trails);
    prev *= vec2(exp2(-uDelta / halfLife), exp2(-uDelta / (0.35 * halfLife)));

    // --- Fresh smoke from the ribbons -----------------------------------------
    float level = (0.25 + 0.75 * uEnergy) * mix(0.15, 1.0, alive);
    float add = 0.0;
    for (int c = 0; c < 2; c++) {
        float along;
        float d = ribbonDist(ribbonSpace(p, c), c, along);
        float w = max(ribbonWidth(along), 1.5 / uResolution.y);
        float body = exp(-(d * d) / (w * w));
        // Most smoke comes off the ribbon's two ends: as the propeller turns
        // and the feedback carries the smoke outwards, each end traces a
        // spiral arm.
        float ends = smoothstep(0.5, 0.95, abs(2.0 * along - 1.0));
        // Beats make the ends flare, so each beat leaves a bright knot that
        // streams out along its arm.
        add += body * (0.02 + 0.3 * ends * (0.6 + 1.6 * uBeat)) * level;
        // Embers: sparse bright specks along the ribbon, gated by the treble.
        vec2 cell = floor(vec2(along * 90.0 + 50.0 * float(c), uFrame * 0.5));
        add += 0.5 * step(1.0 - 0.03 * uTreble * alive, hash12(cell)) * body;
    }

    vec2 s = prev + vec2(add, add * 1.4) * dt;
    s = clamp(s, 0.0, 8.0);
    fragColor = vec4(s, 0.0, 1.0);
}
