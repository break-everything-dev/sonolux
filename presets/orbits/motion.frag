// Orbits motion: integrate each planet's angle by music time. Angular speed
// follows a Kepler-like falloff with radius, sped up by the planet's band.
#include "orbits.glsl"

void main() {
    int k = int(gl_FragCoord.x);
    vec4 st = orbState(k);
    float dt = min(uDelta, 0.1);
    if (uFrame < 0.5) {
        st = vec4(hash11(float(k) + uSeed * 13.0) * TAU, uMusicTime, 0.0, 10.0);
    }
    float dm = clamp(uMusicTime - st.g, 0.0, 0.2);
    float level = mix(st.b, orbLevel(k), 1.0 - exp(-dt / 0.15));
    float r = orbRadius(k);
    float omega = 0.11 * pow(r, -1.5) * (0.35 + 1.4 * level) * p_speed;
    float ang = mod(st.r + omega * dm, TAU);
    // Beat clock (same in every texel): restarts when uBeat jumps.
    float since = st.a + dt;
    if (uBeat > 0.6 && since > 0.3) {
        since = 0.0;
    }
    fragColor = vec4(ang, uMusicTime, level, min(since, 100.0));
}
