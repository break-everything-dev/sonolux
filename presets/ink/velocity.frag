// Ink, velocity pass: advect the velocity by itself (semi-Lagrangian),
// damp it, and add forces: buoyancy (ink is heavier than water and sinks),
// vorticity confinement (keeps the curls that make ink look like ink), a
// gentle stirring that grows with the music's energy, and a downward push
// where a drop or thread enters.
#include "ink.glsl"

vec2 velAt(ivec2 c) {
    ivec2 s = ivec2(uResolution);
    return texelFetch(vel, clamp(c, ivec2(0), s - 1), 0).rg;
}

float curlAt(ivec2 c, vec2 h) {
    return (velAt(c + ivec2(1, 0)).y - velAt(c - ivec2(1, 0)).y) / (2.0 * h.x)
        - (velAt(c + ivec2(0, 1)).x - velAt(c - ivec2(0, 1)).x) / (2.0 * h.y);
}

void main() {
    float dt = simDt();
    ivec2 c = ivec2(gl_FragCoord.xy);
    ivec2 size = ivec2(uResolution);
    vec2 uv = gl_FragCoord.xy / uResolution;
    vec2 p = uvToP(uv);
    vec2 h = cellSize();
    float alive = 1.0 - uSilence;

    // Self-advection.
    vec2 v0 = velAt(c);
    vec2 back = pToUv(p - v0 * dt);
    vec2 v = texture(vel, back).rg;
    v *= exp(-dt * mix(0.35, 0.9, uSilence));

    // Buoyancy: ink sinks in proportion to how much of it there is.
    vec3 ink = texture(dye, uv).rgb;
    float density = dot(ink, vec3(1.0 / 3.0));
    v.y -= 1.8 * density * dt;

    // Vorticity confinement.
    float w = curlAt(c, h);
    vec2 grad = vec2(abs(curlAt(c + ivec2(1, 0), h)) - abs(curlAt(c - ivec2(1, 0), h)),
                     abs(curlAt(c + ivec2(0, 1), h)) - abs(curlAt(c - ivec2(0, 1), h))) / (2.0 * h);
    float gl = length(grad);
    if (gl > 1e-5) {
        vec2 n = grad / gl;
        v += 0.9 * h.y * vec2(n.y, -n.x) * w * dt * 60.0 * 0.02;
    }

    // Stirring: a slow divergence-free current, stronger when it is loud.
    float t = uMusicTime;
    v += curl(p * 1.3 + vec2(0.05 * t, -0.07 * t)) * (0.03 + 0.35 * uEnergy) * p_flow * alive * dt;

    // Drops push down where they land, over the beat pulse.
    vec2 dp = p - dropPos(uBeatCount);
    float r = (0.035 + 0.03 * uBass) * p_drops;
    float disc = exp(-dot(dp, dp) / (r * r));
    v.y -= disc * 4.0 * uBeat * alive * min(p_drops, 1.0) * dt * 8.0;

    // Threads: a gentle downward pour at each source.
    float bands[3] = float[3](uLowMid, uMid, uHighMid);
    for (int i = 0; i < 3; i++) {
        vec2 dq = p - threadPos(i);
        float s = exp(-dot(dq, dq) / 0.0012);
        v.y -= s * bands[i] * 0.6 * p_threads * alive * dt * 8.0;
    }

    // Walls: no flow through the edges of the tank.
    if (c.x == 0 || c.x == size.x - 1) {
        v.x = 0.0;
    }
    if (c.y == 0 || c.y == size.y - 1) {
        v.y = 0.0;
    }
    v = clamp(v, vec2(-2.0), vec2(2.0));
    if (uFrame < 0.5) {
        v = vec2(0.0);
    }
    fragColor = vec4(v, 0.0, 1.0);
}
