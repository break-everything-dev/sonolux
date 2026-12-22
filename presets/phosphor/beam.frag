// Live beam: a Gaussian spot swept along the segment. A real beam moves at
// a fixed rate per sample, so slow parts of the trace (short segments) get
// more light than fast jumps; the light per segment stays constant. Notes
// colour it by pitch, the snare turns it amber, hi-hats glint white; the
// key spot is a round dot in the note's colour.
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

void main() {
    if (vSpot > 0.0) {
        float r = length(vLocal) / max(pxScale(), 0.25);
        float k = vSpot * (1.0 - uSilence) * smallScale()
            * (2.2 * exp(-r * r / 12.0) + 0.6 * glowFalloff(r, 4.0) * smoothstep(vRadius, 0.0, r * pxScale()));
        fragColor = vec4(hueTurn(palette(0.75), vTint) * k, k);
        return;
    }
    float along = clamp(vLocal.x, 0.0, vLen);
    float d = length(vLocal - vec2(along, 0.0));
    float core = exp(-d * d / 1.3);
    float halo = glowFalloff(d, 1.8) * smoothstep(vRadius, 0.0, d) * 0.14;
    float e = beamEnergy(0.35 + 0.8 * dropFresh(), 0.8) * dwell(vLen) * 0.9 * vShare;
    vec3 col = hueTurn(mix(palette(0.78), vec3(1.0), 0.3), vTint);
    if (vHot > 1e-3) {
        col = mix(col, snareColour(col), vHot);
    }
    float k = (core + halo) * e;
    // A hi-hat glint: a small white spark at the segment's start.
    float g = length(vLocal) / max(pxScale(), 0.25);
    float glint = vGlint * smallScale() * (3.0 * exp(-g * g / 6.0) + 0.6 * glowFalloff(g, 2.5) * smoothstep(vRadius, 0.0, g));
    fragColor = vec4(col * k + vec3(glint), k + glint);
}
