// Echo display: the trail as soft light (premultiplied). vUv comes from
// the engine's full-screen vertex stage.
#include "circle.glsl"


void main() {
    vec4 e = texture(echo, vUv);
    float a = clamp(e.a, 0.0, 1.0);
    vec3 rgb = min(e.rgb, vec3(1.0));
    fragColor = vec4(rgb, a);
}
