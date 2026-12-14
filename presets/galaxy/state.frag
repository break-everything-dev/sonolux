// Galaxy beat tracker (1 texel): time since the last beat and its strength.
void main() {
    vec4 prev = texelFetch(state, ivec2(0, 0), 0);
    float since = prev.r + min(uDelta, 0.1);
    float strength = prev.b;
    // A beat is a jump in uBeat (it decays smoothly otherwise).
    if (uBeat > prev.g + 0.25 && since > 0.15) {
        since = 0.0;
        strength = 0.35 + 0.65 * clamp(uBass * 0.6 + uEnergy * 0.6, 0.0, 1.0);
    }
    if (uFrame < 0.5) {
        since = 10.0;
        strength = 0.0;
    }
    fragColor = vec4(min(since, 100.0), uBeat, strength, 1.0);
}
