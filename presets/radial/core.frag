// Radial core: a fine rim at the base of the bars, soft light that pools
// inside it (brighter with the bass), and a ring that eases outwards on
// each beat. All thin or faint, so the wallpaper still shows through.
#include "radial.glsl"

in vec2 vPx;

void main() {
    vec4 g = ringGeom();
    float R = g.z;
    float r = length(vPx);
    float alive = 1.0 - uSilence;
    float hue = 0.62 + 0.08 * sin(uTime * 0.05);
    vec3 tint = palette(hue);

    // Rim: a 1.5 px line just inside the bars.
    float rimR = R - 1.0;
    float rimD = abs(r - rimR) - 0.75;
    float rim = clamp(0.5 - rimD, 0.0, 1.0) * (0.35 + 0.35 * uEnergy) * mix(1.0, 0.6, uSilence);
    float rimGlow = glowFalloff(max(rimD, 0.0), 2.5 + 3.0 * p_glow) * 0.25 * p_glow * (0.4 + 0.6 * uEnergy);

    // Inner light: strongest under the rim, fading towards the centre.
    float inside = 1.0 - smoothstep(rimR - 1.0, rimR + 0.5, r);
    float depth = clamp((rimR - r) / rimR, 0.0, 1.0);
    float pool = exp(-depth * 9.0) * (0.07 + 0.22 * uBass) + exp(-depth * 3.0) * 0.035 * uBass;
    pool *= inside * p_glow * mix(1.0, 0.35, uSilence);

    // Beat ring: leaves the rim on the beat and eases outwards as it fades.
    float t = 1.0 - uBeat;
    float ringR = R + g.w * 1.1 * easeOutCubic(t);
    float ringD = abs(r - ringR);
    float ringW = 1.0 + 2.0 * t;
    float ring = glowFalloff(ringD, ringW) * smoothstep(ringW * 6.0, 0.0, ringD);
    ring *= uBeat * uBeat * 0.9 * alive;

    vec3 rimCol = mix(tint, vec3(1.0), 0.55);
    vec3 ringCol = mix(palette(0.08), vec3(1.0), 0.35);
    vec3 rgb = rimCol * (rim + rimGlow) + tint * pool + ringCol * ring;
    float a = rim + rimGlow * 0.6 + pool * 0.8 + ring * 0.7;

    // Window / full-screen only: a faint atmosphere behind the ring.
    if (uTransparent < 0.5) {
        float reach = R + g.w * 1.25 + 24.0;
        float halo = exp(-abs(r - R) / (R * 0.55)) * smoothstep(reach, R + g.w * 0.4, r);
        halo *= (0.05 + 0.08 * uBass) * p_glow * mix(1.0, 0.5, uSilence);
        rgb += tint * halo;
        a += halo;
    }
    fragColor = vec4(rgb, clamp(a, 0.0, 1.0));
}
