// Galaxy kick tracker (1 texel): time since the last kick and its strength.
void main() {
    vec4 prev = texelFetch(state, ivec2(0, 0), 0);
    float since = prev.r + min(uDelta, 0.1);
    float strength = prev.b;
    // A kick is a jump in uKick (it decays smoothly otherwise).
    if (uKick > prev.g + 0.2 && since > 0.1) {
        since = 0.0;
        strength = uKick;
    }
    if (uFrame < 0.5) {
        since = 10.0;
        strength = 0.0;
    }
    fragColor = vec4(min(since, 100.0), uKick, strength, 1.0);
}
