// Ring shape. Texel i covers angle u = i / 255 from the top (u = 0, bass)
// to the bottom (u = 1, treble) of one half; the other half mirrors it.
// r: live spikes (quick attack, quick release). g, b, a: echo layers, each
// a slower follower of the one before, so a hit rolls out through the
// layers like an afterimage.

// The very top of the analysed range is usually empty; stop a bit short.
const float SPAN = 0.9;

void main() {
    int i = int(gl_FragCoord.x);
    float u = float(i) / 255.0;
    float x = u * SPAN;
    // Light smoothing across neighbouring bins (sigma ~1.5 bins).
    const float BIN = 1.0 / 512.0;
    float s = 0.0;
    float n = 0.0;
    for (int k = -3; k <= 3; k++) {
        float w = exp(-0.5 * float(k * k) / 2.25);
        s += w * spectrum(clamp(x + float(k) * BIN, 0.0, 1.0));
        n += w;
    }
    float v = s / n * (0.8 + 0.7 * u);
    // Contrast: peaks become spikes, the floor stays near the ring.
    v = pow(clamp(v * 1.1, 0.0, 2.0), 1.6);
    v = 1.0 - exp(-1.6 * v);
    // Taper towards the bottom so the treble doesn't fray the ring.
    v *= mix(1.0, 0.55, smoothstep(0.7, 1.0, u));

    vec4 prev = texelFetch(spikes, ivec2(i, 0), 0);
    float dt = clamp(uDelta, 0.0, 0.1);
    float live = mix(prev.r, v, 1.0 - exp(-dt * (v > prev.r ? 40.0 : 14.0)));
    float e1 = mix(prev.g, live, 1.0 - exp(-dt * 7.0));
    float e2 = mix(prev.b, e1, 1.0 - exp(-dt * 4.0));
    float e3 = mix(prev.a, e2, 1.0 - exp(-dt * 2.5));
    fragColor = vec4(live, e1, e2, e3);
}
