// Shared by the bars shaders: which slice of the spectrum each bar shows.

// Log-frequency range of bar i of n: (x0, x1, centre), all 0..1.
vec3 barRange(int i, int n) {
    float j = float(i);
    float count = float(n);
    if (p_mirror || p_stereo) {
        // Centre-out: the middle bars show the bass, the edges the treble.
        float d = abs(float(i) - float(n - 1) * 0.5);
        j = (n % 2 == 0) ? d - 0.5 : d;
        count = float((n + 1) / 2);
    }
    return vec3(j / count, (j + 1.0) / count, (j + 0.5) / count);
}

// Bar level 0..1: band average with a gentle lift so quiet bars stay readable.
// In stereo the left half shows the left speaker and the right half the
// right one (an odd middle bar shows both).
float barLevel(int i, int n) {
    vec3 r = barRange(i, n);
    float side = float(i) - float(n - 1) * 0.5;
    float v = !p_stereo || side == 0.0 ? band(r.x, r.y)
        : side < 0.0 ? bandL(r.x, r.y) : bandR(r.x, r.y);
    v *= p_sensitivity;
    return clamp(pow(clamp(v, 0.0, 4.0), 0.85), 0.0, 1.0);
}

int barCount() {
    return clamp(p_bars, 1, 256);
}
