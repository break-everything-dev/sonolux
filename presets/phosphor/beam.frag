// Live beam: a Gaussian spot swept along the segment. A real beam moves at
// a fixed rate per sample, so slow parts of the trace (short segments) get
// more light than fast jumps; the light per segment stays constant.
#include "phosphor.glsl"

in vec2 vLocal;
flat in float vLen;
flat in float vRadius;
flat in float vT;

void main() {
    float along = clamp(vLocal.x, 0.0, vLen);
    float d = length(vLocal - vec2(along, 0.0));
    float core = exp(-d * d / 1.3);
    float halo = glowFalloff(d, 1.8) * smoothstep(vRadius, 0.0, d) * 0.14;
    float e = beamEnergy() * dwell(vLen) * 1.3;
    vec3 col = mix(palette(0.78), vec3(1.0), 0.45);
    float k = (core + halo) * e;
    fragColor = vec4(col * k, k);
}
