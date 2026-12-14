// Nebula Clouds light-up envelopes: each beat sets a target for the next of
// four slots (the embedded stars cycle through them). The envelope eases
// towards that target (~80 ms) while the target fades (~0.6 s), so a beat
// swells one region of gas and lets it settle: a pulse, never a flash.
// r = envelope, g = last uBeat (slot 0 is read), b = target.
void main() {
    int k = int(gl_FragCoord.x);
    vec4 st = texelFetch(lights, ivec2(k, 0), 0);
    float lastBeat = texelFetch(lights, ivec2(0, 0), 0).g;
    float dt = min(uDelta, 0.1);
    float target = st.b * exp(-dt / 0.6);
    bool newBeat = uBeat > lastBeat + 0.25;
    if (newBeat && int(mod(uBeatCount, 4.0)) == k) {
        float strength = clamp(0.35 + 0.6 * uBass + 0.25 * uEnergy, 0.0, 1.0);
        target = max(target, strength * (1.0 - uSilence));
    }
    float env = st.r + (target - st.r) * (1.0 - exp(-dt / 0.08));
    if (uFrame < 0.5) {
        env = 0.0;
        target = 0.0;
    }
    fragColor = vec4(env, uBeat, target, 1.0);
}
