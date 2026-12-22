// Persistence: the beam's energy added to the phosphor screen (half size,
// softer). Scaled by the frame time so any frame rate glows the same. The
// screen also keeps the colour each trace was burnt in (g: the note's hue
// turn, b: the snare's amber, both weighted by energy), so the afterglow
// fades in the colours the music gave it. The key spot burns a dot that
// fades with the phosphor, so a melody leaves a short trail of dots.
#include "phosphor.glsl"

in vec2 vLocal;
flat in float vLen;
flat in float vRadius;
flat in float vT;
flat in float vShare;
flat in float vTint;
flat in float vHot;
flat in float vGlint;
flat in float vSpot;
flat in float vPale;

void main() {
    if (vSpot > 0.0) {
        float r = length(vLocal) / max(pxScale(), 0.25);
        float e = vSpot * (1.0 - uSilence) * smallScale() * exp(-r * r / 20.0) * clamp(uDelta, 0.0, 0.1) * 25.0;
        fragColor = vec4(e, e * vTint, 0.0, 0.0);
        return;
    }
    float along = clamp(vLocal.x, 0.0, vLen);
    float d = length(vLocal - vec2(along, 0.0));
    float spot = exp(-d * d / 1.2) + 0.15 * glowFalloff(d, 1.5) * smoothstep(vRadius, 0.0, d);
    float e = beamEnergy(0.1, 1.6, 0.2) * dwell(vLen) * spot * clamp(uDelta, 0.0, 0.1) * 1.6 * vShare;
    fragColor = vec4(e, e * vTint, e * vHot, 0.0);
}
