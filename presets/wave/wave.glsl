// Shared by the wave preset's shaders: the curve buffer layout, the
// resolution scale and the line's colour.

// Points along the line (texels in the `curve` and `range` buffers).
const int CURVE_POINTS = 1024;

// Size of lines and glow relative to a 1080p output, so the look holds
// from a corner widget or gallery thumbnail up to a 4K screen.
float uiScale() {
    return clamp(uOutputResolution.y / 1080.0, 0.35, 2.0);
}

// Half thickness of the line's core, output pixels: the bass gives it weight.
float coreHalfWidth() {
    return max(0.5 * p_thickness * uiScale() * (1.0 + 0.4 * uBass), 0.55);
}

// Glow radius around the core, output pixels: it opens up with loudness,
// so a drop reads bigger than a groove.
float glowRadius() {
    return p_glow * (6.0 + 2.5 * p_thickness) * uiScale() * (0.75 + 0.6 * uEnergy);
}

// Curve samples between two polyline points: about one output pixel apart,
// so small outputs don't trace sub-pixel wiggles (scribbles), large ones
// keep every sample.
int curveStride() {
    return max(int(floor(float(CURVE_POINTS - 1) / max(uOutputResolution.x, 1.0))), 1);
}

// Polyline points on either side of a pixel that can reach it with their
// glow (the distance search window, in strides).
int curveWindow() {
    float seg = float(curveStride()) * uOutputResolution.x / float(CURVE_POINTS - 1);
    float reach = coreHalfWidth() + glowRadius() + 1.5;
    return clamp(int(ceil(reach / max(seg, 1e-3))) + 1, 2, 16);
}

// Vertical scale from the stored shape (-1..1) to output pixels; the bass
// swells it a little.
float curveAmp() {
    return p_amplitude * 0.42 * uOutputResolution.y * (1.0 + 0.25 * uBass);
}

// Palette coordinate for the line at x.
float lineHue(float x, int channel) {
    float drift = 0.06 * sin(uTime * 0.07);
    return clamp(0.45 + 0.5 * x + drift + 0.12 * float(channel), 0.0, 1.0);
}
