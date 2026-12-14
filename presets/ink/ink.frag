// Ink, dye pass: carry last frame's ink along the flow, let it fade (and
// settle out faster near the floor of the tank), and pour in new ink: a
// drop on each beat, coloured by which part of the spectrum is strongest,
// and three thin threads fed by the low-mid, mid and high-mid bands.
#include "ink.glsl"

void main() {
    float dt = simDt();
    vec2 uv = vUv;
    vec2 p = uvToP(uv);
    float alive = 1.0 - uSilence;

    vec2 v = texture(vel, uv).rg;
    vec3 ink = texture(dye, pToUv(p - v * dt)).rgb;
    if (uFrame < 0.5) {
        ink = vec3(0.0);
    }
    float halfLife = mix(3.0, 14.0, p_linger) * mix(1.0, 0.5, uSilence);
    halfLife *= mix(0.35, 1.0, smoothstep(-1.0, -0.6, p.y));
    ink *= exp2(-dt / halfLife);

    // Beat drop: colour from the band balance (bass -> deep, mids -> middle,
    // treble -> light end of the palette), with a little variety per beat.
    // Dark water: bass -> palette(0.3), mids -> 0.56, treble -> 0.82 (the
    // palette's pure top end can turn olive when dim; 0.82 stays clean).
    float bandSum = max(uBass + uMid + uTreble, 1e-3);
    float jitter = 0.12 * (hash11(uBeatCount + 0.5) - 0.5);
    float tb = (0.12 * uBass + 0.42 * uMid + 0.68 * uTreble) / bandSum;
    tb = clamp(tb + jitter, 0.05, 0.8);
    float tg = clamp((0.3 * uBass + 0.56 * uMid + 0.82 * uTreble) / bandSum + jitter, 0.25, 0.88);
    vec2 dp = p - dropPos(uBeatCount);
    float r = (0.035 + 0.03 * uBass) * p_drops;
    float disc = exp(-dot(dp, dp) / (r * r));
    ink += inkDye(tg, tb) * disc * uBeat * 30.0 * alive * min(p_drops, 1.0) * dt;

    // Threads.
    float bands[3] = float[3](uLowMid, uMid, uHighMid);
    for (int i = 0; i < 3; i++) {
        vec2 dq = p - threadPos(i);
        float s = exp(-dot(dq, dq) / 0.0006);
        float drift = 0.05 * sin(0.05 * uTime + float(i));
        float tc = 0.25 + 0.2 * float(i) + drift;
        float tcg = 0.3 + 0.26 * float(i) + drift;
        // A gentle base trickle while music plays, so quiet intros draw too.
        float rate = (p_paper ? 0.12 : 0.3) * smoothstep(0.02, 0.08, uEnergy) + bands[i];
        ink += inkDye(tcg, tc) * s * rate * 6.0 * p_threads * alive * dt;
    }
    fragColor = vec4(clamp(ink, 0.0, 6.0), 1.0);
}
