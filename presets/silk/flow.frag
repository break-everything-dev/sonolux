// Temporally smoothed, low-passed waveform (one texel per position along
// the ribbons) plus slow bass and energy envelopes (same value in every
// texel).
void main() {
    float x = (gl_FragCoord.x - 0.5) / 255.0;
    vec4 prev = texelFetch(flow, ivec2(int(gl_FragCoord.x), 0), 0);
    float alive = 1.0 - uSilence;
    // Low-pass along x: 13-tap triangle filter over ~6 % of the waveform, so
    // treble-rich drops ripple the ribbons instead of fraying their edges.
    vec2 w = vec2(0.0);
    for (int k = -6; k <= 6; k++) {
        float xs = clamp(x * 0.5 + 0.25 + float(k) * 0.005, 0.0, 1.0);
        w += vec2(waveL(xs), waveR(xs)) * float(7 - abs(k));
    }
    w = w / 49.0 * alive;
    float dt = clamp(uDelta, 0.0, 0.1);
    vec2 wave = mix(prev.rg, w, 1.0 - exp(-dt / 0.12));
    float bass = mix(prev.b, uBass * alive, 1.0 - exp(-dt / 0.3));
    float energy = mix(prev.a, uEnergy * alive, 1.0 - exp(-dt / 0.6));
    fragColor = vec4(wave, bass, energy);
}
