// Polygon Shards state: separation follows loudness (eased: quick to break,
// slow to reassemble); strong beats add a shatter impulse.
void main() {
    vec4 st = texelFetch(state, ivec2(0, 0), 0);
    float dt = min(uDelta, 0.1);
    if (uFrame < 0.5) {
        st = vec4(0.0, 0.0, uSeed * TAU, 0.0);
    }
    float target = smoothstep(0.56, 0.84, uEnergy) * (1.0 - uSilence) * p_shatter;
    bool newBeat = uBeat > st.g + 0.25;
    float sep = st.r;
    if (newBeat) {
        sep += 0.22 * smoothstep(0.62, 0.8, uEnergy) * p_shatter;
    }
    float tau = target > sep ? 0.25 : 1.0;
    sep = clamp(mix(sep, target, 1.0 - exp(-dt / tau)), 0.0, 2.0);
    float spin = mod(st.b + dt * (0.12 + 0.5 * uEnergy) * p_speed, 1000.0);
    fragColor = vec4(sep, uBeat, spin, 1.0);
}
