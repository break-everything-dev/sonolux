// Cymatics grains: tiny glowing points. Airborne grains are a touch bigger,
// dimmer and whiter (motion blur); settled grains add up into bright lines.
#include "cymatics.glsl"

out vec3 vColor;
flat out float vSigma;
flat out float vSize;

void main() {
    int i = gl_InstanceID;
    vec4 g = texelFetch(sand, ivec2(i % 256, i / 256), 0);
    vec2 s = g.xy * cymPlate();
    gl_Position = vec4(s.x / uAspect, s.y, 0.0, 1.0);

    float px = uResolution.y / 540.0;
    float air = clamp(g.z * 2.0, 0.0, 1.0);
    float h = hash11(float(i) * 0.37);
    float inten = cymIntensity();
    // The drop pushes the sand towards the palette's hot end.
    vec3 col = palette(0.66 + 0.2 * h + 0.12 * inten);
    // Treble: occasional glints on settled grains.
    float glint = uTreble * smoothstep(0.92, 1.0, hash12(vec2(float(i), floor(uTime * 6.0)))) * (1.0 - air);
    col = mix(col, vec3(1.0), 0.3 * glint);
    // Brighter with the music (about 2.5x from intro to drop).
    // (Airborne grains are larger, so dimmer per pixel: hops read as
    // scatter, not as a flash.)
    float b = (0.4 + 0.9 * glint) * mix(1.0, 0.35, air) * mix(1.0, 0.75, uSilence) * (1.1 + 1.9 * inten);
    b *= 24000.0 / float(max(uInstanceCount, 4000)) * 0.6 + 0.4;
    vSigma = (0.6 + 0.6 * air) * px;
    vSize = 2.0 * ceil(vSigma * 2.5) + 1.0;
    vColor = col * b;
    gl_PointSize = vSize;
}
