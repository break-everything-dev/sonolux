// Shared by the phosphor shaders: where the beam is at waveform sample i.

// Pixel scale of the current target relative to the output (the phosphor
// screen is half size).
float pxScale() {
    return uResolution.y / max(uOutputResolution.y, 1.0);
}

// Below ~270 px (thumbnails, tiny widgets) the beam's pixel-sized spot
// would cover a large share of the scope: shrink its halo and light with
// the output instead.
float smallScale() {
    return clamp(min(uOutputResolution.x, uOutputResolution.y) / 270.0, 0.25, 1.0);
}

// Scope radius in pixels of the current target.
float scopeRadius() {
    return 0.45 * min(uResolution.x, uResolution.y) * p_size * (1.0 + 0.06 * uBass);
}

#ifdef SONOLUX_VERTEX
// Beam position for sample i, in pixels. X = left, Y = right (delayed by
// `spread` samples), turned 45 degrees so a centred (mono) sound stands
// upright; with a delay, mono sounds open into loops and rosettes.
vec2 beamPoint(int i) {
    int a = clamp(i, 0, 1023);
    int b = clamp(i - p_spread, 0, 1023);
    float l = texelFetch(deflect, ivec2(a, 0), 0).r;
    float r = texelFetch(deflect, ivec2(b, 0), 0).g;
    float gain = 0.95 / max(texelFetch(level, ivec2(0), 0).r, 0.08);
    vec2 v = rot(0.25 * PI) * vec2(l, r) * gain;
    // Soft limit so the loudest peaks stay on the screen.
    v /= 1.0 + 0.6 * max(length(v) - 0.7, 0.0);
    return 0.5 * uResolution + v * scopeRadius();
}
#endif

// Light per pixel of trace scales with 1 / segment length (a slow beam
// dwells longer). Measured against the scope's size so a bigger scope
// isn't dimmer.
float dwell(float len) {
    return scopeRadius() / 140.0 / max(len, 1.2 * pxScale());
}

// Energy the beam deposits per sample: brighter with louder music, gone at
// silence (so no dot burns into the middle of the screen).
float beamEnergy() {
    return p_brightness * smallScale() * (0.35 + 0.65 * uEnergy) * (1.0 + 0.2 * uBeat) * (1.0 - uSilence)
        * smoothstep(0.0, 0.06, uEnergy);
}
