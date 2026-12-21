// Fractal Bloom steering: the Julia parameter c rides just inside the main
// cardioid of the Mandelbrot set, c = s (e^{i2pi t}/2 - e^{i4pi t}/4).
// Near rational angles t = p/q the Julia set is a q-petalled flower. The
// music moves t slowly and the energy presses c towards the boundary (more
// intricate petals), smoothed over seconds, so the shape follows the
// sections of a song rather than each beat. c stays inside the cardioid:
// just outside it the set turns to dust whose look flips with the smallest
// change in c, which reads as random flicker rather than music. The drums
// (applied unsmoothed in julia.frag) stand out against this calm shape.
void main() {
    vec4 st = texelFetch(seed, ivec2(0, 0), 0);
    float dt = min(uDelta, 0.1);
    float T = 0.4 * uMusicTime * p_speed;
    if (uFrame < 0.5) {
        st = vec4(0.3, 0.97, 1.0, uSeed * TAU);
    }
    float sweep = 0.5 + 0.5 * sin(T * 0.1 + uSeed * 6.0);
    float t = 0.22 + 0.26 * sweep + 0.015 * sin(T * 0.23);
    // Calm: well inside the cardioid (soft, round petals). Loud: close to
    // its edge (fine, many-armed petals).
    float s = 0.97 + 0.029 * clamp(uEnergy, 0.0, 1.0);
    s = mix(s, 0.97, uSilence);
    float zoom = 1.0 + 0.18 * sin(T * 0.06) + 0.04 * uBass;

    float th = mix(st.r, t, 1.0 - exp(-dt / 0.6));
    float sc = mix(st.g, s, 1.0 - exp(-dt / (s > st.g ? 2.5 : 4.0)));
    float zm = mix(st.b, zoom, 1.0 - exp(-dt / 0.5));
    float rotA = mod(st.a + dt * (0.02 + 0.05 * uEnergy) * p_speed, TAU);
    fragColor = vec4(th, sc, zm, rotA);
}
