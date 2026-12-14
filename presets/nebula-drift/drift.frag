// Nebula Drift, feedback pass. The smoke buffer holds gas, not colour:
//   r = density (HDR), g = density-weighted palette offset (so streams from
//   different sources keep their own tint), b = heat (fresh gas, fades fast).
// Last frame's gas is carried along a slowly changing, divergence-free
// current (two curl-noise layers, a gentle swirl and a bass-driven outward
// breath) and faded. Then fresh gas is breathed in: two waveform loops (left
// and right channel) circle each other like a binary star, and three
// band-driven emitters wander about. The composite turns density into colour.
#include "nebula.glsl"

// One mirror-symmetric polar oscilloscope loop centred at c: its soft line
// intensity at p, with brighter dashes travelling round it.
float waveLoop(vec2 p, vec2 c, float radius, float amp, float spin, bool right) {
    vec2 d = p - c;
    float r = length(d);
    float a = mod(atan(d.y, d.x) - spin + PI, TAU) - PI;
    float x = 0.2 + 0.6 * abs(a) / PI;
    float w = right ? 0.5 * (softWave(x) + waveR(x)) : 0.5 * (softWave(x) + waveL(x));
    float rc = radius + amp * w;
    // At least ~1.3 texels wide so the loop never aliases on small buffers.
    float width = max(0.007 + 0.006 * uEnergy, 2.6 / uResolution.y);
    float dl = (r - rc) / width;
    // The current pulls each dash out into its own wisp, which is what makes
    // the smoke look like smoke rather than a smeared tube.
    float dash = 0.25 + 0.75 * smoothstep(-0.2, 0.9, sin(a * 5.0 + 1.7 * spin));
    return exp(-dl * dl) * dash;
}

void main() {
    float dt = frameScale();
    float t = uMusicTime * p_speed;
    float alive = 1.0 - uSilence;
    vec2 p = centered(vUv);
    float r = length(p);

    // --- Carry the old gas --------------------------------------------------
    // Two curl layers drifting in different directions, so the current
    // changes shape over time instead of sliding as a whole.
    vec2 flow = curl(p * 1.15 + vec2(0.10 * t, -0.06 * t))
        + 0.55 * curl(rot(1.7) * p * 2.6 + vec2(-0.08 * t, 0.05 * t + 3.0));
    float drive = (0.5 + 0.9 * uEnergy) * p_speed;
    // Swirl around the centre, strongest in the middle; mids add spin.
    float swirl = (0.003 + 0.007 * uMid) * drive / (0.45 + r);
    // Bass (and an eased beat) breathe the clouds outwards: sampling a little
    // nearer the centre makes everything expand.
    float zoom = (0.0008 + 0.004 * uBass + 0.005 * uBeat) * mix(1.0, 0.3, uSilence);
    vec2 q = rot(swirl * dt) * p * (1.0 - zoom * dt) - flow * (0.0058 * drive * dt);

    // A single filtered tap plus a whisper of blur: enough to let the gas
    // diffuse, little enough to keep its wisps.
    vec2 uv = toUv(q);
    vec2 px = 0.6 / uResolution;
    vec3 prev = 0.8 * texture(smoke, uv).rgb
        + 0.05 * (texture(smoke, uv + vec2(px.x, px.y)).rgb + texture(smoke, uv + vec2(-px.x, px.y)).rgb
            + texture(smoke, uv + vec2(px.x, -px.y)).rgb + texture(smoke, uv + vec2(-px.x, -px.y)).rgb);

    // Fade: density half-life between ~0.25 s and ~2.5 s; heat fades faster.
    float halfLife = mix(0.25, 2.5, p_trails * p_trails);
    float keep = exp2(-uDelta / halfLife);
    prev *= vec3(keep, keep, exp2(-uDelta / (0.3 * halfLife)));

    // --- Fresh gas --------------------------------------------------------
    float level = mix(0.15, 1.0, alive) * (0.3 + 0.7 * uEnergy);
    vec3 add = vec3(0.0);

    // Binary waveform loops orbiting the centre; bass widens the orbit and
    // the loops. Each loop has its own tint offset.
    float orbit = 0.07 * t + 0.6 * sin(0.04 * t);
    float sep = 0.34 + 0.10 * uBass;
    float loopR = 0.15 + 0.08 * uBass + 0.03 * uBeat;
    float amp = 0.09 * (0.4 + 0.6 * uEnergy);
    for (int k = 0; k < 2; k++) {
        float side = k == 0 ? 1.0 : -1.0;
        vec2 c = rot(orbit) * vec2(side * sep * uAspect * 0.8, 0.0);
        float line = waveLoop(p, c, loopR, amp, -side * (0.5 * t + 0.3 * uTime), k == 1);
        float gas = line * 0.10 * p_waveform * level * (1.0 + 0.6 * uBeat);
        float tint = side * 0.10 * sin(0.05 * uTime + 0.03 * t);
        add += gas * vec3(1.0, tint, 1.0);
    }

    // Three emitters wander on slow Lissajous paths; low-mid, mid and
    // high-mid each feed one, each with its own tint.
    float bands[3] = float[3](uLowMid, uMid, uHighMid);
    for (int i = 0; i < 3; i++) {
        float fi = float(i);
        vec2 c = vec2(uAspect * 0.6 * sin(t * (0.13 + 0.05 * fi) + fi * 2.1),
                      0.6 * cos(t * (0.11 + 0.04 * fi) + fi * 1.3 + 0.7));
        float e = bands[i];
        float rad = 0.05 + 0.08 * e;
        vec2 d = (p - c) / rad;
        float gas = exp(-dot(d, d)) * (0.003 + 0.03 * e) * mix(0.35, 1.0, alive);
        add += gas * vec3(1.0, 0.16 * (fi - 1.0), 0.5);
    }

    vec3 s = prev + add * dt;
    // Keep the feedback bounded and free of NaNs whatever happens.
    s = clamp(s, vec3(0.0, -4.0, 0.0), vec3(8.0, 4.0, 8.0));
    fragColor = vec4(s, 1.0);
}
