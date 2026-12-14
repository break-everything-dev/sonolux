// Temporally smoothed, low-passed waveform (one texel per position along
// the ribbons) plus a slow bass envelope (same value in every texel).
void main() {
    float x = (gl_FragCoord.x - 0.5) / 255.0;
    vec4 prev = texelFetch(flow, ivec2(int(gl_FragCoord.x), 0), 0);
    float alive = 1.0 - uSilence;
    // Low-pass along x: 9 taps over ~4 % of the buffer.
    vec2 w = vec2(0.0);
    for (int k = -4; k <= 4; k++) {
        float xs = clamp(x * 0.5 + 0.25 + float(k) * 0.005, 0.0, 1.0);
        w += vec2(waveL(xs), waveR(xs));
    }
    w = w / 9.0 * alive;
    float dt = clamp(uDelta, 0.0, 0.1);
    vec2 wave = mix(prev.rg, w, 1.0 - exp(-dt / 0.12));
    float bass = mix(prev.b, uBass * alive, 1.0 - exp(-dt / 0.3));
    fragColor = vec4(wave, bass, 1.0);
}
