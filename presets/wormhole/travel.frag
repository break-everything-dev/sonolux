// Integrates the travelled distance: speed follows the (smoothed) energy,
// so quiet passages drift and drops rush. Also keeps slow audio envelopes.
// x = distance, y = slow energy, z = slow bass, w = roll angle.
#include "wormhole.glsl"

void main() {
    vec4 prev = texelFetch(travel, ivec2(0, 0), 0);
    float dt = clamp(uDelta, 0.0, 0.1);
    float alive = 1.0 - uSilence;
    float energy = mix(prev.y, uEnergy * alive, 1.0 - exp(-dt / 0.5));
    float bass = mix(prev.z, uBass * alive, 1.0 - exp(-dt / 0.25));
    float speed = p_speed * (1.2 + 26.0 * energy * energy);
    float dist = mod(prev.x + dt * speed, PERIOD);
    // The tunnel rolls slowly, a little faster with the mids.
    float roll = mod(prev.w + dt * p_twist * (0.05 + 0.25 * uMid * alive), TAU);
    fragColor = vec4(dist, energy, bass, roll);
}
