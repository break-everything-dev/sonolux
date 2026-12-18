// Hyperspace flight state: integrate speed (music-reactive), and run the
// warp envelope: strong beats kick it up quickly, it relaxes over ~1 s.
#include "hyperspace.glsl"

void main() {
    float dt = min(uDelta, 0.1);
    if (gl_FragCoord.x > 1.0) {
        // Texel 1: heading. Slow, so the flight turns rather than jerks.
        float steer = uFrame < 0.5 ? 0.0 : hsSteer();
        fragColor = vec4(mix(steer, uBalance, 1.0 - exp(-dt / 0.6)), 0.0, 0.0, 1.0);
        return;
    }
    vec4 st = hsFlight();
    if (uFrame < 0.5) {
        st = vec4(0.0, 0.3, 0.0, 0.0);
    }
    // Warp: a new beat (jump in uBeat) with real weight behind it.
    float warp = st.b;
    bool newBeat = uBeat > st.a + 0.25;
    float strength = clamp((uBass - 0.45) * 2.0 + (uEnergy - 0.55) * 2.0, 0.0, 1.0);
    if (newBeat) {
        warp = max(warp, strength);
    }
    warp *= exp(-dt / 0.55);

    float alive = 1.0 - uSilence;
    float target = (0.25 + 2.6 * uEnergy * uEnergy + 0.9 * uBass) * alive + 0.12;
    target = target * p_speed + 9.0 * warp * p_warp;
    float speed = mix(st.g, target, 1.0 - exp(-dt / 0.35));
    float travel = mod(st.r + speed * dt, HS_DEPTH);
    fragColor = vec4(travel, speed, warp, uBeat);
}
