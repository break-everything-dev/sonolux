// Persistence: the beam's energy added to the phosphor screen (half size,
// softer). Scaled by the frame time so any frame rate glows the same.
#include "phosphor.glsl"

in vec2 vLocal;
flat in float vLen;
flat in float vRadius;
flat in float vT;

void main() {
    float along = clamp(vLocal.x, 0.0, vLen);
    float d = length(vLocal - vec2(along, 0.0));
    float spot = exp(-d * d / 1.2) + 0.15 * glowFalloff(d, 1.5) * smoothstep(vRadius, 0.0, d);
    float e = beamEnergy() * dwell(vLen) * spot * clamp(uDelta, 0.0, 0.1) * 1.6;
    fragColor = vec4(e, 0.0, 0.0, 0.0);
}
