// Warp Bloom, spark sprites: one point per spark, read from the state
// buffer. Dead sparks are moved off screen.
#include "warp.glsl"

out vec3 vColour;
out float vFade;
out float vGain;

void main() {
    int id = gl_VertexID;
    vec4 s = texelFetch(sparks, ivec2(id % SPARKS_W, id / SPARKS_W), 0);
    float age = uTime - s.r;
    float life = sparkLife(s.a);
    if (s.a <= 0.0 || age < 0.0 || age > life) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        gl_PointSize = 1.0;
        vColour = vec3(0.0);
        vFade = 0.0;
        vGain = 0.0;
        return;
    }
    vec2 p = sparkPos(s, age);
    float x = age / life;
    // Quick ignition, long fade.
    vFade = smoothstep(0.0, 0.05, x) * (1.0 - x) * (1.0 - x);
    vColour = sparkColour(s);
    // Drawn twice: into the half-resolution trails (dimmer, they smear into
    // streaks) and on top of the output (small, crisp heads).
    bool intoTrail = uResolution.y < 0.75 * uOutputResolution.y;
    vGain = intoTrail ? 0.45 : 1.0;
    float px = uResolution.y / 540.0;
    float size = (intoTrail ? 3.0 : 2.0) + 3.0 * hash11(s.a * 5.3);
    gl_PointSize = max(size * (1.0 - 0.5 * x) * px, 1.5);
    gl_Position = vec4(p.x / uAspect, p.y, 0.0, 1.0);
}
