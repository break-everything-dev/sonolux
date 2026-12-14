// Shared by the wave preset's shaders: the smoothed, tapered waveform curve.

// Channel value at x (0..1): instance 0 = left (or the mono mix), 1 = right.
float waveChannel(float x, int channel) {
    if (!p_stereo) {
        return wave(x);
    }
    return channel == 0 ? waveL(x) : waveR(x);
}

// Gaussian-smoothed sample; `smoothing` widens the kernel up to ~10 samples (sigma).
float smoothWave(float x, int channel) {
    float sigma = mix(0.35, 10.0, p_smoothing * p_smoothing) / 1024.0;
    float sum = 0.0;
    float norm = 0.0;
    for (int k = -4; k <= 4; k++) {
        float o = float(k) * 0.75;
        float w = exp(-0.5 * o * o);
        sum += w * waveChannel(x + o * sigma, channel);
        norm += w;
    }
    return sum / norm;
}

// Curve height in pixels at x for the given channel.
float curveY(float x, int channel) {
    // Taper both ends so the line eases out of the edges of the surface.
    float taper = smoothstep(0.0, 0.07, x) * smoothstep(1.0, 0.93, x);
    float swell = 1.0 + 0.25 * uBass;
    float amp = p_amplitude * 0.42 * uResolution.y * swell;
    float y = clamp(smoothWave(x, channel) * amp * taper, -uResolution.y, uResolution.y);
    return p_position * uResolution.y + y;
}

// Palette coordinate for the line at x.
float lineHue(float x, int channel) {
    float drift = 0.06 * sin(uTime * 0.07);
    return clamp(0.45 + 0.5 * x + drift + 0.12 * float(channel), 0.0, 1.0);
}
