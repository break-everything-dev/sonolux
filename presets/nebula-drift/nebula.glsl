// Nebula Drift: helpers shared by the preset's passes.

// Frames' worth of time since the last frame (1 at 60 fps), clamped so a
// stall never makes the flow jump.
float frameScale() {
    return clamp(uDelta * 60.0, 0.25, 4.0);
}

// Centred coordinates (x in -aspect..aspect, y in -1..1) back to 0..1 uv.
vec2 toUv(vec2 p) {
    return (p / vec2(uAspect, 1.0)) * 0.5 + 0.5;
}

// Light Gaussian smoothing of the mono waveform (5 taps), so the loop that
// feeds the smoke is a soft curve rather than a jagged scribble.
float softWave(float x) {
    const float s = 2.5 / 1024.0;
    return 0.4 * wave(x) + 0.2 * (wave(x - s) + wave(x + s)) + 0.1 * (wave(x - 2.0 * s) + wave(x + 2.0 * s));
}
