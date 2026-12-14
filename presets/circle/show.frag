// Echo display: the trail as soft light (premultiplied). vUv comes from
// the engine's full-screen vertex stage.
#include "circle.glsl"


void main() {
    vec4 e = max(texture(echo, vUv), 0.0);
    // Soft cap: overlapping echoes approach full strength without piling up
    // into a flat, milky disc. Colour scales with alpha (premultiplied).
    float a = 1.0 - exp(-e.a);
    vec3 rgb = min(e.rgb * (a / max(e.a, 1e-4)), vec3(a));
    // Echoes are a hint of the past, half as strong as the lines.
    fragColor = vec4(rgb, a) * 0.5;
}
