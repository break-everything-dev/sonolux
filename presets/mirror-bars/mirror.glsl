// Shared by the mirror-bars shaders: layout and per-bar levels.

int mirrorBars() {
    return clamp(p_bars, 2, 192);
}

// Height of the horizon line, px.
float horizonY() {
    return floor(uResolution.y * 0.5) + 0.5;
}

// Longest bar, px (each half gets a little under half the surface).
float mirrorMaxLen() {
    return uResolution.y * 0.44;
}

// Log-frequency slice of bar i of n: (x0, x1, centre) in 0..1.
vec3 mirrorRange(int i, int n) {
    float j = float(i);
    float count = float(n);
    if (p_centre_out) {
        float d = abs(float(i) - float(n - 1) * 0.5);
        j = (n % 2 == 0) ? d - 0.5 : d;
        count = float((n + 1) / 2);
    }
    // The top of the analysed range is usually empty; stop a little short.
    const float SPAN = 0.93;
    return vec3(j / count, (j + 1.0) / count, (j + 0.5) / count) * SPAN;
}

// One channel's average over [x0, x1] (four filtered taps).
float channelBand(float x0, float x1, bool left) {
    float sum = 0.0;
    for (int k = 0; k < 4; k++) {
        float x = mix(x0, x1, (float(k) + 0.5) / 4.0);
        sum += left ? spectrumL(x) : spectrumR(x);
    }
    return sum * 0.25;
}

// Average level across the whole spectrum (16 taps).
float mirrorMean() {
    return band(0.0, 0.93);
}

// Bar level 0..1 with a slight treble lift. Loud, dense passages lift every
// bin at once, so part of the spectrum's mean is taken off first (the drop
// keeps its spectral shape instead of becoming a flat wall), then a soft
// knee eases the tallest bars in rather than clipping them.
float mirrorLevel(vec3 r, bool left, float mean) {
    float v = channelBand(r.x, r.y, left) * (0.85 + 0.4 * r.z);
    float floorLevel = 0.6 * mean;
    v = max(v - floorLevel, 0.0) / max(1.0 - floorLevel, 0.3) * p_sensitivity;
    return (1.0 - exp(-2.4 * v)) / (1.0 - exp(-2.4));
}
