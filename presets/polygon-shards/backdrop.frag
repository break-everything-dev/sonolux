// Polygon Shards backdrop (window / full-screen only): cold dark gradient
// with a soft glow behind the crystal that swells with the bass.
void main() {
    if (uTransparent > 0.5 || !p_backdrop) {
        fragColor = vec4(0.0);
        return;
    }
    vec2 s = centered();
    float r = length(s * vec2(0.8, 1.0));
    vec3 col = mix(palette(0.12), palette(0.02), smoothstep(0.0, 1.6, r));
    col += palette(0.5) * glowFalloff(r, 0.35 + 0.1 * uBass) * (0.08 + 0.12 * uBass) * mix(1.0, 0.5, uSilence);
    fragColor = vec4(col, 1.0);
}
