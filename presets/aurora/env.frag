// Two texels of state: slowly smoothed audio (texel 0) and phases integrated
// from it (texel 1), so the curtains sway and shimmer at a music-driven
// *speed* without jumping.

void main() {
    int i = int(gl_FragCoord.x);
    vec4 a = texelFetch(env, ivec2(0, 0), 0);
    vec4 b = texelFetch(env, ivec2(1, 0), 0);
    float dt = clamp(uDelta, 0.0, 0.1);
    float alive = 1.0 - uSilence;
    vec4 target = vec4(uBass, clamp(0.6 * uMid + 0.4 * uLowMid, 0.0, 1.0), uEnergy, uTreble) * alive;
    a = mix(a, target, 1.0 - exp(-dt / vec4(0.35, 0.6, 1.2, 0.3)));
    if (i == 0) {
        fragColor = a;
        return;
    }
    // Folds travel faster with the bass; fine rays shimmer with the treble.
    float sway = b.x + dt * p_speed * (0.15 + 1.4 * a.x);
    float shimmer = b.y + dt * (0.3 + 5.0 * a.w);
    fragColor = vec4(mod(sway, 1024.0 * TAU), mod(shimmer, 4096.0), 0.0, 0.0);
}
