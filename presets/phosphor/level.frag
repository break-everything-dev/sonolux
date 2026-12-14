// Automatic gain for the scope: the trace's peak over this frame (every
// other sample), smoothed so it jumps up at once but relaxes over a few
// seconds. Keeps quiet and loud passages both filling the screen.

void main() {
    float m = 0.0;
    for (int i = 0; i < 1024; i += 2) {
        vec2 s = texelFetch(deflect, ivec2(i, 0), 0).rg;
        m = max(m, max(abs(s.r), abs(s.g)));
    }
    float prev = texelFetch(level, ivec2(0), 0).r;
    float dt = clamp(uDelta, 0.0, 0.1);
    float rate = m > prev ? 12.0 : 0.6;
    float g = mix(prev, m, 1.0 - exp(-dt * rate));
    fragColor = vec4(max(g, 0.0), 0.0, 0.0, 1.0);
}
