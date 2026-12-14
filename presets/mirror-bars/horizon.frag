// Horizon: a fine neon line that tapers towards the edges, a soft band of
// light around it that swells with the music, and a glint at the centre
// that blooms on each beat.
#include "mirror.glsl"

in vec2 vPx;

void main() {
    float W = uResolution.x;
    float x = vPx.x / W;
    float dy = abs(vPx.y);
    float alive = 1.0 - uSilence;

    // Taper: full strength in the middle, fading out at both edges.
    float taper = smoothstep(0.0, 0.18, x) * smoothstep(1.0, 0.82, x);
    float centre = exp(-pow((x - 0.5) * 3.2, 2.0));

    float line = clamp(1.1 - dy, 0.0, 1.0) * mix(0.3, 0.85, taper) * (0.55 + 0.45 * uEnergy);
    float band = glowFalloff(dy, 3.0 + 4.0 * p_glow) * smoothstep(18.0 + 30.0 * p_glow, 0.0, dy);
    // Softer on the desktop: a wide band of light washes light wallpapers out.
    band *= (0.08 + 0.22 * uEnergy) * p_glow * mix(0.4, 1.0, taper) * mix(1.0, 0.6, uTransparent);

    // Beat glint: widens and fades as the beat eases.
    float spread = 0.06 + 0.25 * (1.0 - uBeat);
    float glint = exp(-pow((x - 0.5) / spread, 2.0)) * glowFalloff(dy, 2.0 + 6.0 * uBeat);
    glint *= uBeat * 0.6 * alive * p_glow;

    float rest = mix(1.0, 0.5, uSilence);
    vec3 lineCol = mix(palette(0.55), vec3(1.0), 0.55 + 0.25 * centre);
    vec3 glowCol = palette(0.5 + 0.08 * centre);
    vec3 rgb = (lineCol * line + glowCol * band + mix(palette(0.8), vec3(1.0), 0.5) * glint) * rest;
    float a = (line + band * 0.6 + glint * 0.6) * rest;
    fragColor = vec4(rgb, clamp(a, 0.0, 1.0));
}
