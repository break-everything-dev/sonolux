// Spiral Smoke: helpers shared by the preset's passes.

// Frames' worth of time since the last frame (1 at 60 fps), clamped.
float frameScale() {
    return clamp(uDelta * 60.0, 0.25, 4.0);
}

// Centred coordinates (x in -aspect..aspect, y in -1..1) back to 0..1 uv.
vec2 toUv(vec2 p) {
    return (p / vec2(uAspect, 1.0)) * 0.5 + 0.5;
}

// Smoothed waveform of one channel (0 = left, 1 = right), 5 taps.
float chan(float x, int c) {
    return c == 0 ? waveL(x) : waveR(x);
}
float softWave(float x, int c) {
    const float s = 3.0 / 1024.0;
    return 0.4 * chan(x, c) + 0.2 * (chan(x - s, c) + chan(x + s, c))
        + 0.1 * (chan(x - 2.0 * s, c) + chan(x + 2.0 * s, c));
}

// A ribbon's frame: a propeller turning about the centre on the music
// clock, so the zooming feedback winds the smoke off its ends into spiral
// arms. Two ribbons (left and right channel) cross at right angles.
vec2 ribbonSpace(vec2 p, int c) {
    float t = uMusicTime;
    return rot(-(0.55 * t + 1.2 * sin(0.07 * t) + 0.5 * PI * float(c))) * p;
}

// Signed distance (across) from the waveform ribbon, plus the 0..1
// position along it (in `along`). The ribbon passes through the centre and
// tapers to points at both ends; bass makes it longer.
float ribbonDist(vec2 q, int c, out float along) {
    float half_len = (0.34 + 0.14 * uBass) * (c == 0 ? 1.0 : 0.8);
    float x = clamp(q.x / (2.0 * half_len) + 0.5, 0.0, 1.0);
    along = x;
    float taper = smoothstep(0.0, 0.25, x) * smoothstep(1.0, 0.75, x);
    float amp = (0.06 + 0.07 * uBass) * (0.4 + 0.6 * uEnergy);
    float d = q.y - softWave(0.1 + 0.8 * x, c) * amp * taper;
    // Past the ends, measure to the end point so the tips are round.
    float over = max(abs(q.x) - half_len, 0.0);
    return sqrt(d * d + over * over) * (d < 0.0 ? -1.0 : 1.0);
}

// Half width of the ribbon (centred units) at position x along it, swelling
// in the middle and with the bass and the beat.
float ribbonWidth(float x) {
    float swell = 0.35 + 0.65 * sin(PI * clamp(x, 0.0, 1.0));
    return (0.012 + 0.012 * uBass + 0.008 * uBeat) * p_ribbon * swell;
}
