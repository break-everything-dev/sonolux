// Dust: one small quad per particle, placed from the simulation state.
#include "halo.glsl"

out vec2 vLocal;       // px from the particle centre
flat out float vSize;  // dot radius, px
flat out float vGlow;  // beat glow 0..1.5
flat out float vHue;   // palette coordinate
flat out float vTwinkle;

void main() {
    int i = gl_InstanceID;
    vec4 s = texelFetch(dust_state, ivec2(i % 32, i / 32), 0);
    vec3 h = hash33(vec3(float(i), 3.0, uSeed * 100.0));
    float R0 = haloRadius();
    float th = s.y + haloSpin();
    vec2 centre = haloCentre() + vec2(sin(th), cos(th)) * s.x * R0;

    float size = mix(0.7, 1.9, h.x * h.x) * haloScale() / 360.0;
    float twinkle = 0.55 + 0.45 * sin(uTime * (2.0 + 5.0 * h.y) + h.z * TAU) * uTreble + 0.45 * (1.0 - uTreble);
    vSize = max(size, 0.6);
    vGlow = s.w;
    vHue = haloHue(0.6 * (abs(mod(th + PI, TAU) - PI) / PI) + uTime * 0.01 + 0.25 * h.z);
    vTwinkle = twinkle;

    float reach = vSize * 4.0 + 2.0;
    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1)) * 2.0 - 1.0;
    vLocal = corner * reach;
    gl_Position = vec4((centre + vLocal) / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
