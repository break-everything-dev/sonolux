// Ink, velocity pass: advect the velocity by itself (semi-Lagrangian),
// damp it, and add forces: buoyancy (ink is heavier than water and sinks),
// vorticity confinement (keeps the curls that make ink look like ink), a
// gentle stirring that grows with the music's energy and with a riser,
// and the music's own pushes: each kick plunges a jet in where its drop
// lands, each snare spins a whirl, each note drops a small bead, and a
// riser's bubbles rise from the floor.
#include "ink.glsl"
#include "music.glsl"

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
    float flow = clamp(p_flow, 0.0, 2.5);

    vec4 kick = musicAt(T_KICK);
    vec4 snare = musicAt(T_SNARE);
    vec4 note = musicAt(T_NOTE);
    vec4 rs = musicAt(T_RISER);
    float wind = riserWind(rs);
    float open = dropOpen(rs);
    float boom = dropRelease(rs);

    // Self-advection.
    vec2 v0 = velAt(c);
    vec2 back = pToUv(p - v0 * dt);
    vec2 v = texture(vel, back).rg;
    v *= exp(-dt * mix(0.6, 0.9, uSilence));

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

    // Stirring: a slow divergence-free current, stronger when it is loud
    // and churning harder as a riser builds.
    float t = uMusicTime;
    vec2 q = p * 1.3 + vec2(0.05 * t, -0.07 * t);
    float stir = (0.03 + 0.35 * uEnergy) * flow * alive + 2.2 * wind * flow;
    v += curl(q + vec2(0.0, uTime * 0.6 * wind)) * stir * dt;

    // Kick: a jet plunges in where its drop lands, and a wider, gentler
    // one shoves the ink below it aside. One push on the frame of the hit,
    // so it lands at once at any frame rate.
    if (hitNow(kick)) {
        vec2 dp = dropPos(kick.a);
        float r = (0.07 + 0.03 * open + 0.03 * boom) * clamp(p_drops, 0.3, 2.0);
        float k = kick.b * (1.0 + 0.5 * open + 0.5 * boom) * flow * alive * min(clamp(p_drops, 0.0, 2.0), 1.0);
        v += plungeAt(p, dp, r) * 1.1 * k;
        v += plungeAt(p, dp - vec2(0.0, 0.25), 0.3) * 0.35 * k;
    }
    // The drop's first kick also blows the froth upwards from the floor:
    // a great jet up the middle and two smaller ones at the sides.
    if (hitNow(kick) && boom > 0.05) {
        float b = boom * flow * alive;
        v -= plungeAt(p, vec2(0.0, -0.72), 0.4) * 1.3 * b;
        v -= plungeAt(p, vec2(0.6 * outAspect(), -0.78), 0.24) * 0.9 * b;
        v -= plungeAt(p, vec2(-0.6 * outAspect(), -0.78), 0.24) * 0.9 * b;
    }
    // A short pour after the hit keeps the jet going for a moment.
    vec2 dk = p - dropPos(kick.a);
    float rk = (0.05 + 0.02 * open) * clamp(p_drops, 0.3, 2.0);
    v.y -= exp(-dot(dk, dk) / (rk * rk)) * hitEnv(kick, 0.08) * 30.0 * flow * alive * min(clamp(p_drops, 0.0, 2.0), 1.0) * dt;

    // Snare: a whirl spins up in the middle depths, turning one way and
    // then the other on alternate snares, so the tank does not keep
    // turning.
    if (hitNow(snare)) {
        float dir = mod(snare.a, 2.0) < 0.5 ? 1.0 : -1.0;
        v += swirlAt(p, whirlPos(snare.a), 0.22 + 0.05 * open) * 1.9 * dir * snare.b * flow * alive;
    }

    // Note: a small bead drops in at the surface where its pitch sits.
    if (hitNow(note)) {
        float pitch = musicAt(T_PITCH).r;
        v += plungeAt(p, notePos(pitch), 0.055) * 0.7 * note.b * flow * alive;
    }

    // Riser: bubbles rise from the floor, more streams as it builds.
    float fz = fizzAt(p, wind, 0.05);
    v.y += fz * 7.0 * flow * alive * dt;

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
    v = clamp(v, vec2(-3.0), vec2(3.0));
    if (uFrame < 0.5) {
        v = vec2(0.0);
    }
    fragColor = vec4(v, 0.0, 1.0);
}
