// Phosphor decay: the screen fades exponentially (time constant set by the
// persistence parameter) and is capped so a parked beam can't run away.

void main() {
    float dt = clamp(uDelta, 0.0, 0.1);
    float tau = mix(0.05, 0.6, p_persistence);
    float e = texture(screen, vUv).r * exp(-dt / tau);
    // Faint afterglow also drains at a steady rate, so it vanishes within a
    // fraction of a second instead of piling up into a milky disc (most
    // visible over light wallpapers). Bright traces keep their persistence.
    e = max(e - dt * 0.3, 0.0);
    fragColor = vec4(min(e, 4.0), 0.0, 0.0, 0.0);
}
