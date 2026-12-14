// Stained Glass light sweep: every other beat starts a soft band of light
// moving across the window (direction varies), so the glass shimmers in time
// without flashing.
void main() {
    vec4 st = texelFetch(sweep, ivec2(0, 0), 0);
    float dt = min(uDelta, 0.1);
    if (uFrame < 0.5) {
        st = vec4(100.0, 0.0, 0.0, 0.6);
    }
    float since = st.r + dt;
    float strength = st.b;
    float dir = st.a;
    bool newBeat = uBeat > st.g + 0.25;
    if (newBeat && mod(uBeatCount, 2.0) < 0.5 && since > 0.6) {
        since = 0.0;
        strength = clamp(0.25 + 0.6 * uBass + 0.4 * uEnergy, 0.0, 1.0);
        dir = 0.5 + 0.6 * sin(uBeatCount * 1.7);
    }
    fragColor = vec4(min(since, 100.0), uBeat, strength, dir);
}
