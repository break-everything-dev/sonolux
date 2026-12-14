// Cymatics sand: each grain is thrown about in proportion to how much the
// plate moves under it and slides down the slope of psi^2 towards the
// nearest nodal line. Grains that reach a node stop moving.
#include "cymatics.glsl"

void main() {
    ivec2 tc = ivec2(gl_FragCoord.xy);
    int i = tc.y * 256 + tc.x;
    vec4 g = texelFetch(sand, tc, 0);
    if (i >= p_grains) {
        fragColor = g;
        return;
    }
    if (uFrame < 0.5 || g.w < 0.5) {
        // Sprinkle evenly over the plate.
        vec2 h = hash22(vec2(float(i), 3.7 + uSeed));
        fragColor = vec4(h * 2.0 - 1.0, 0.0, 1.0);
        return;
    }
    float dt = min(uDelta, 0.05);
    float drive = cymDrive();
    vec3 s = cymShape(g.xy);
    float motion = abs(s.x) * 0.5;   // 0 on a node, 1 on the strongest antinode

    // Bouncing: random hop scaled by local plate motion.
    vec2 r = hash22(vec2(float(i) + 0.5, uFrame)) * 2.0 - 1.0;
    float hop = (motion + 0.03) * drive;
    vec2 p = g.xy + r * hop * 2.8 * dt;
    // Drift towards the nodal lines: down the gradient of psi^2.
    vec2 grad = s.x * s.yz;
    float gl = length(grad);
    vec2 slide = gl > 1e-5 ? grad / gl * min(gl, 6.0) : vec2(0.0);
    p -= slide * (0.04 + 0.12 * drive) * dt * 0.4;

    // Beats make the grains jump: a short coherent hop in a random direction
    // per grain and beat (about 2 % of the frame height in total), after
    // which the slide back to the nodal lines resettles them.
    vec2 kick = hash22(vec2(float(i) * 0.71, mod(uBeatCount, 997.0))) * 2.0 - 1.0;
    float beatHop = beatSwell() * (1.0 - uSilence) * (0.5 + 0.5 * cymIntensity());
    p += kick * beatHop * 0.35 * dt;

    // Keep grains on the plate (bounce off the rim).
    p = clamp(p, vec2(-0.995), vec2(0.995));
    // z: how airborne the grain is (eased), for rendering.
    float z = mix(g.z, max(hop, beatHop * 0.6), 1.0 - exp(-dt / 0.08));
    fragColor = vec4(p, z, 1.0);
}
