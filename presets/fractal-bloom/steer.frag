// Fractal Bloom steering: the Julia parameter c rides just inside the main
// cardioid of the Mandelbrot set, c = s (e^{i2pi t}/2 - e^{i4pi t}/4).
// Near rational angles t = p/q the Julia set is a q-petalled flower. The
// music moves t slowly (mids nudge it), the bass presses c towards the
// boundary (more intricate), and beats push it just outside (s > 1), where
// the set bursts into dust before settling back. Everything is smoothed so
// the shape never jitters.
void main() {
    vec4 st = texelFetch(seed, ivec2(0, 0), 0);
    float dt = min(uDelta, 0.1);
    float T = uMusicTime * p_speed;
    if (uFrame < 0.5) {
        st = vec4(0.3, 0.97, 1.0, uSeed * TAU);
    }
    float sweep = 0.5 + 0.5 * sin(T * 0.1 + uSeed * 6.0);
    float t = 0.22 + 0.26 * sweep + 0.04 * (uMid - 0.3) + 0.015 * sin(T * 0.23);
    // Calm: just inside the cardioid (a connected, softly petalled set).
    // Loud: pushed out into the bulbs and beyond (many-armed flowers and
    // glittering dust). Beats add a short extra push.
    float s = 0.99 + 0.012 * uBass + 0.045 * uEnergy * uEnergy
            + 0.03 * p_burst * uBeat * uBeat * smoothstep(0.3, 0.7, uEnergy);
    s = mix(s, 0.985, uSilence);
    float zoom = 1.0 + 0.18 * sin(T * 0.06) + 0.08 * uBass;

    float th = mix(st.r, t, 1.0 - exp(-dt / 0.6));
    float sc = mix(st.g, s, 1.0 - exp(-dt / (s > st.g ? 0.06 : 0.35)));
    float zm = mix(st.b, zoom, 1.0 - exp(-dt / 0.5));
    float rotA = mod(st.a + dt * (0.03 + 0.12 * uEnergy) * p_speed, TAU);
    fragColor = vec4(th, sc, zm, rotA);
}
