// Slow audio envelopes for the studio lights: x = energy, y = bass.
void main() {
    vec4 e = texelFetch(env, ivec2(0, 0), 0);
    float dt = clamp(uDelta, 0.0, 0.1);
    float alive = 1.0 - uSilence;
    e.x = mix(e.x, uEnergy * alive, 1.0 - exp(-dt / 0.6));
    e.y = mix(e.y, uBass * alive, 1.0 - exp(-dt / 0.35));
    fragColor = e;
}
