// Echo fade: the previous trail, scaled up around the centre so echoes
// drift outwards, fading as they go and cooling towards the palette's
// deep end.
#include "circle.glsl"


void main() {
    float dt = clamp(uDelta, 0.0, 0.1);
    float grow = 1.0 + dt * (0.16 + 0.22 * uEnergy);
    vec2 src = 0.5 + (vUv - 0.5) / grow;
    // Four diagonal half-texel taps: an even, gentle blur everywhere. Without
    // it the bilinear resampling blurs unevenly and leaves a faint cross
    // along the centre lines, where the zoom offset is zero.
    vec2 h = 0.5 / uResolution;
    vec4 prev = 0.25 * (texture(echo, src + vec2(h.x, h.y)) + texture(echo, src + vec2(-h.x, h.y))
        + texture(echo, src + vec2(h.x, -h.y)) + texture(echo, src + vec2(-h.x, -h.y)));
    float decay = exp(-dt * 1.9);
    vec4 c = prev * decay;
    // Cool towards violet as they age (keeps premultiplication: same alpha).
    vec3 cool = palette(0.18) * max(c.a, 0.0) * 1.6;
    c.rgb = mix(c.rgb, min(cool, vec3(c.a)), clamp(dt * 1.2, 0.0, 1.0));
    fragColor = max(c, 0.0);
}
