// Shared by the neon-skyline passes: which slice of the spectrum each tower
// shows. Centre-out: downtown (the middle) is the bass, the edges treble.

int towerCount() {
    return clamp(p_towers, 4, 63);
}

// The last texel of the levels buffer holds slow audio envelopes instead of
// a tower: x = energy, y = bass, z = mids.
const int ENV_TEXEL = 63;

// Eased beat swell: 0 on the beat frame, peaks ~90 ms later and fades by
// ~250 ms (uBeat = (1 - age / 0.25 s)^2), so neon pulses never flash.
float beatSwell() {
    if (uBeat <= 0.0) {
        return 0.0;
    }
    float a = 1.0 - sqrt(clamp(uBeat, 0.0, 1.0));
    return sin(PI * a) * (1.0 - a) * 1.55;
}

// Log-frequency range of tower i: (x0, x1).
vec2 towerBand(int i, int n) {
    float d = abs(float(i) - float(n - 1) * 0.5) / (float(n) * 0.5);   // 0 centre .. ~1 edge
    float f0 = clamp(d * 0.92, 0.0, 0.95);
    return vec2(f0, f0 + 0.92 / float(n));
}
