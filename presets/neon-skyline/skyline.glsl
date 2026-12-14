// Shared by the neon-skyline passes: which slice of the spectrum each tower
// shows. Centre-out: downtown (the middle) is the bass, the edges treble.

int towerCount() {
    return clamp(p_towers, 4, 64);
}

// Log-frequency range of tower i: (x0, x1).
vec2 towerBand(int i, int n) {
    float d = abs(float(i) - float(n - 1) * 0.5) / (float(n) * 0.5);   // 0 centre .. ~1 edge
    float f0 = clamp(d * 0.92, 0.0, 0.95);
    return vec2(f0, f0 + 0.92 / float(n));
}
