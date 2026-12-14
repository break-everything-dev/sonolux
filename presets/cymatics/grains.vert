// Cymatics grains: tiny glowing points. Airborne grains are a touch bigger,
// dimmer and whiter (motion blur); settled grains add up into bright lines.
#include "cymatics.glsl"

out vec3 vColor;
flat out float vSigma;
flat out float vSize;

void main() {
    int i = gl_InstanceID;
    vec4 g = texelFetch(sand, ivec2(i % 256, i / 256), 0);
    vec2 s = g.xy * CYM_PLATE;
    gl_Position = vec4(s.x / uAspect, s.y, 0.0, 1.0);

    float px = uResolution.y / 540.0;
    float air = clamp(g.z * 2.0, 0.0, 1.0);
    float h = hash11(float(i) * 0.37);
    vec3 col = palette(0.72 + 0.22 * h);
    // Treble: occasional glints on settled grains.
    float glint = uTreble * smoothstep(0.92, 1.0, hash12(vec2(float(i), floor(uTime * 6.0)))) * (1.0 - air);
    col = mix(col, vec3(1.0), 0.3 * glint);
    float b = (0.4 + 0.9 * glint) * mix(1.0, 0.5, air) * mix(1.0, 0.75, uSilence);
    b *= 24000.0 / float(max(uInstanceCount, 4000)) * 0.6 + 0.4;
    vSigma = (0.6 + 0.6 * air) * px;
    vSize = 2.0 * ceil(vSigma * 2.5) + 1.0;
    vColor = col * b;
    gl_PointSize = vSize;
}
