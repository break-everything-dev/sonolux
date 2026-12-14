// Shared by the radial shaders: layout of the ring and the bar levels.

// Ring geometry in pixels: (centre x, centre y, base radius, longest bar).
// The base radius breathes with the bass; everything scales with the
// smaller side of the surface so the ring fits a short desktop strip too.
vec4 ringGeom() {
    float m = min(uResolution.x, uResolution.y);
    float s = m * p_size;
    float breathe = 1.0 + 0.09 * uBass + 0.035 * uBeat;
    float calm = 0.012 * sin(uTime * 0.9) * uSilence;
    float r = s * 0.25 * (breathe + calm);
    float len = s * 0.215;
    return vec4(0.5 * uResolution, r, len);
}

// Slow rotation, driven by music time so it idles when the music is quiet.
float ringSpin() {
    return uMusicTime * 0.05 * p_spin;
}

int ringBars() {
    return clamp(p_bars, 2, 256) & ~1;
}

// Mirrored frequency slice of bar i of n: (x0, x1, centre) in 0..1.
// Bar 0 sits at the top; both halves run bass (top) -> treble (bottom).
vec3 radialRange(int i, int n) {
    int half_n = max(n / 2, 1);
    int j = i < half_n ? i : n - 1 - i;
    float c = float(half_n);
    // The very top of the analysed range is usually empty; stop a bit short.
    const float SPAN = 0.94;
    return vec3(float(j) / c, float(j + 1) / c, (float(j) + 0.5) / c) * SPAN;
}

// Bars 0..n/2-1 run down the right-hand side and show the right channel;
// the other half shows the left channel, so stereo pans tilt the ring.
bool radialIsLeft(int i, int n) {
    return i >= n / 2;
}

// Average of one channel over [x0, x1] (a few filtered taps).
float radialBand(float x0, float x1, bool left) {
    float sum = 0.0;
    for (int k = 0; k < 4; k++) {
        float x = mix(x0, x1, (float(k) + 0.5) / 4.0);
        sum += left ? spectrumL(x) : spectrumR(x);
    }
    return sum * 0.25;
}

// Shape a raw magnitude into a bar level 0..1, with a gentle tilt so the
// treble half stays lively.
float radialShape(float v, float x) {
    v *= p_sensitivity * (0.85 + 0.45 * x);
    return clamp(pow(clamp(v, 0.0, 4.0), 0.8), 0.0, 1.0);
}
