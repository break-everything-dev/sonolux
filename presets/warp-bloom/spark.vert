// Warp Bloom, spark sprites: one point per spark, read from the state
// buffer (state and motion rows). Dead sparks are moved off screen.
#include "warp.glsl"

out vec3 vColour;
out float vFade;
out float vGain;

void main() {
    int id = gl_VertexID;
    ivec2 cell = ivec2(id % SPARKS_W, id / SPARKS_W);
    vec4 s = texelFetch(sparks, cell, 0);
    vec4 m = texelFetch(sparks, cell + ivec2(0, SPARK_ROWS), 0);
    float age = uTime - s.r;
    float life = m.z;
    if (s.a <= 0.0 || age < 0.0 || age > life || life <= 0.0) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        gl_PointSize = 1.0;
        vColour = vec3(0.0);
        vFade = 0.0;
        vGain = 0.0;
        return;
    }
    vec2 p = sparkPos(s, m, age);
    float x = age / life;
    float kind = floor(s.a);
    float seed = fract(s.a);
    // Quick ignition, long fade; glints flash and go, riser sparks fade in
    // as they are drawn in.
    vFade = smoothstep(0.0, kind == K_RISER ? 0.3 : 0.05, x) * (1.0 - x) * (1.0 - x);
    vColour = sparkColour(s, m);
    // Drawn twice: into the half-resolution trails (dimmer, they smear into
    // streaks) and on top of the output (small, crisp heads).
    bool intoTrail = uResolution.y < 0.75 * uOutputResolution.y;
    vGain = intoTrail ? 0.45 : 1.0;
    // Sizes (in pixels at 540 lines) by kind: glints and riser sparks
    // small, the drop's burst the biggest.
    float base = kind == K_HAT ? 1.5 : (kind == K_RISER ? 2.0 : (kind == K_SNARE ? 3.0 : 2.5));
    float spread = kind == K_HAT ? 1.5 : (kind == K_DROP ? 3.5 : 3.0);
    vGain *= kind == K_HAT || kind == K_NOTE ? 2.0 : (kind == K_SNARE ? 1.6 : 1.3);
    // Sizes are relative to the target height; points too small to draw
    // are drawn at 1.5 px and dimmed by the area ratio, so the light a
    // spark adds is the same at every resolution.
    float px = uResolution.y / 540.0;
    float size = ((intoTrail ? 1.0 : 0.0) + base + spread * hash11(seed * 5.3)) * (1.0 - 0.5 * x) * px;
    float drawn = max(size, 1.5);
    vGain *= (size * size) / (drawn * drawn);
    gl_PointSize = drawn;
    gl_Position = vec4(p.x / uAspect, p.y, 0.0, 1.0);
}
