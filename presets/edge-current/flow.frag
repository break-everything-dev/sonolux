// Edge Current, pass 1: run the current. It advances by the music's pace
// (uMusicRate: about 0.3 when calm, 2 or more when loud), integrated here so
// changing Speed never makes it jump; strong beats start a surge.
void main() {
    vec4 st = texelFetch(flow, ivec2(0, 0), 0);
    if (uFrame < 0.5) {
        st = vec4(uSeed, 0.0, 0.0, 0.0);
    }
    float dt = min(uDelta, 0.1);
    float alive = 1.0 - uSilence;
    // Laps per second, rising with the square of the pace so the change
    // shows: about a minute a lap in a quiet scene, 3 s in a loud one.
    float pace = min(uMusicRate, 2.5);
    float rate = (0.01 + 0.08 * pace * pace) * p_speed * mix(0.15, 1.0, alive);
    float run = fract(st.r + rate * dt);
    float surge = st.g * exp(-dt / 0.45);
    if (uBeat > st.b + 0.25) {
        surge = max(surge, clamp(0.3 + 0.8 * uBass, 0.0, 1.0));
    }
    fragColor = vec4(run, surge, uBeat, 1.0);
}
