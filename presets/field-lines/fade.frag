// Field lines trails: exponential fade. The time constant follows the
// music-time rate: long and lingering in calm passages, crisper when the
// music races. The drop's first kick clears the riser's knot at once so
// the burst lands on dark space.
#include "field.glsl"

void main() {
    vec4 prev = texelFetch(trail, ivec2(gl_FragCoord.xy), 0);
    float dt = min(uDelta, 0.1);
    float rate = magStep() / max(dt * p_speed, 1e-4);
    float tau = mix(0.05, 1.4, p_trails * p_trails) * mix(1.6, 0.6, smoothstep(0.3, 2.5, rate));
    tau *= 1.0 - 0.75 * magDrop(0.15);
    fragColor = prev * exp(-dt / max(tau, 1e-3));
}
