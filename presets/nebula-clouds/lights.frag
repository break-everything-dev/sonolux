// Nebula Clouds flash envelopes: each beat lights the next of four slots
// (the hidden stars cycle through them), easing in fast and out over ~0.7 s
// so beats bloom rather than flash.
void main() {
    int k = int(gl_FragCoord.x);
    vec4 st = texelFetch(lights, ivec2(k, 0), 0);
    float lastBeat = texelFetch(lights, ivec2(0, 0), 0).g;
    float dt = min(uDelta, 0.1);
    float env = st.r * exp(-dt / 0.7);
    bool newBeat = uBeat > lastBeat + 0.25;
    if (newBeat && int(mod(uBeatCount, 4.0)) == k) {
        env = max(env, clamp(0.3 + 0.9 * uBass + 0.3 * uEnergy, 0.0, 1.2));
    }
    if (uFrame < 0.5) {
        env = 0.0;
    }
    fragColor = vec4(env, uBeat, 0.0, 1.0);
}
