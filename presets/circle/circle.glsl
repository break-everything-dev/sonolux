// Shared by the circle shaders: the ring's layout and the looped waveform.

// (centre x, centre y, rest radius, amplitude) in pixels of the current
// target. Sized from the smaller side, so the ring fits a short strip too.
vec4 ringGeom() {
    float m = min(uResolution.x, uResolution.y);
    float r = m * 0.29 * (1.0 + 0.10 * uBass + 0.03 * uBeat);
    float amp = m * 0.17 * p_amplitude;
    return vec4(0.5 * uResolution, r, amp);
}

// Pixel scale for line widths and glow in the current target: relative to
// a 1080p output (so a thumbnail or corner widget gets proportionally fine
// lines rather than a white donut), times the target's size relative to the
// output (the echo buffer is drawn at half size).
float pxScale() {
    float ui = clamp(min(uOutputResolution.x, uOutputResolution.y) / 1080.0, 0.1, 2.0);
    return ui * uResolution.y / max(uOutputResolution.y, 1.0);
}

// Number of points around the ring (texels in the shape buffer).
const int RING_POINTS = 512;

float ringAngle(float x) {
    return x * TAU + uMusicTime * 0.06 * p_spin;
}

#ifdef SONOLUX_VERTEX
// Shaped waveform at ring point k (wraps around), for one channel.
float ringValue(int k, int channel) {
    vec4 s = texelFetch(shape, ivec2((k % RING_POINTS + RING_POINTS) % RING_POINTS, 0), 0);
    return channel == 0 || !p_stereo ? s.r : s.g;
}

// Point k of the ring, in pixels.
vec2 ringPoint(int k, int channel, vec4 g) {
    float v = ringValue(k, channel);
    float r = g.z + clamp(v * g.w, -0.75 * g.z, 1.4 * g.w);
    float a = ringAngle(float(k) / float(RING_POINTS));
    return g.xy + r * vec2(sin(a), cos(a));
}
#endif

// Palette coordinate for a channel at x: left leans pink, right leans cyan,
// with a slow drift around the ring.
float ringHue(float x, int channel) {
    float drift = 0.05 * sin(TAU * x + uTime * 0.11);
    return (channel == 0 ? 0.40 : 0.62) + drift;
}
