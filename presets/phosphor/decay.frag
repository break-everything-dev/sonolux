// Phosphor decay: the screen fades exponentially (time constant set by the
// persistence parameter, longer as a riser builds and after a drop) and is
// capped so a parked beam can't run away. The colour channels (energy
// times the note's hue turn and the snare's amber) fade with the energy,
// so each trace keeps its colour. The drop's first kick wipes the screen.
#include "phosphor.glsl"

void main() {
    float dt = clamp(uDelta, 0.0, 0.1);
    vec4 prev = texture(screen, vUv);
    float tau = mix(0.05, 0.6, p_persistence) * (1.0 + 1.6 * riserWind() + 0.5 * dropOpen());
    float e = prev.r * exp(-dt / tau);
    // Faint afterglow also drains at a steady rate, so it vanishes within a
    // fraction of a second instead of piling up into a milky disc (most
    // visible over light wallpapers). Bright traces keep their persistence.
    e = max(e - dt * 0.3, 0.0);
    // The drop clears the build-up within ~0.15 s.
    vec4 rs = evGet(EV_RISER);
    if (rs.b > 0.0 && rs.g < 0.15) {
        e *= exp(-dt / 0.03);
    }
    e = min(e, 4.0);
    float keep = prev.r > 1e-6 ? e / prev.r : 0.0;
    fragColor = vec4(e, prev.g * keep, prev.b * keep, 0.0);
}
