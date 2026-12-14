// Shared by the pulse-ring shaders: ring geometry and the bass shake.

// Smaller side of the current target, px.
float haloScale() {
    return min(uResolution.x, uResolution.y);
}

// Resting ring radius, px: the bass gives it weight.
float haloRadius() {
    return haloScale() * 0.25 * (1.0 + 0.1 * uBass + 0.04 * uBeat);
}

// Spikes reach this far beyond the ring at full level, px.
float haloSpikeLen() {
    return haloScale() * 0.17 * p_spikes;
}

// Ring centre with the bass shake: a small, quick jitter that only shows
// on heavy bass, plus a soft dip on each beat. Smooth noise, never jumps.
vec2 haloCentre() {
    float t = uTime * 7.0;
    vec2 jitter = vec2(noise(vec2(t, 1.7)), noise(vec2(3.1, t)));
    float amount = p_shake * haloScale() * 0.012 * pow(uBass, 2.0);
    return 0.5 * uResolution + jitter * amount - vec2(0.0, 1.0) * p_shake * haloScale() * 0.006 * uBeat;
}

// Rotation of the whole figure, from music time.
float haloSpin() {
    return uMusicTime * 0.04 * p_spin;
}

// Palette coordinate for a hue position x that may run past 1 (colours
// shift with angle and time): a triangle wave over the palette's bright
// part, so any palette works without a seam and nothing turns dark.
float haloHue(float x) {
    float tri = 1.0 - abs(fract(x) * 2.0 - 1.0);
    return 0.42 + 0.58 * tri;
}
