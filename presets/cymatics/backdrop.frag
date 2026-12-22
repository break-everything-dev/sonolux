// Cymatics backdrop: a dark brushed-bronze plate on its centre post, lit by
// a soft overhead light, with a faint shimmer where the plate moves most:
// brighter as each note rings it, a riser builds or the kick's wave passes.
#include "cymatics.glsl"

void main() {
    vec2 s = centered();
    vec2 P = cymPlate();
    vec2 p = s / P;           // plate coordinates
    float drive = cymDrive();

    // Studio backdrop.
    vec3 col = palette(0.05) * (0.45 + 0.55 * exp(-dot(s, s) * 0.45));
    // Warm light spilling off the glowing sand onto the table round the plate.
    float sd = sdBox(s, P);
    col += palette(0.55) * 0.05 * exp(-max(sd, 0.0) * 6.0) * (0.4 + drive);

    // Plate: rounded square with a 1px-soft edge and a thin bevel highlight.
    float d = sdRoundBox(s, P, 0.02);
    float inside = aaFill(d);
    float shadow = smoothstep(0.12, 0.0, d - 0.02) * 0.6;
    col *= 1.0 - shadow * (1.0 - inside);

    // Brushed metal: fine directional grain + broad light pool.
    float brush = noise(vec2(p.x * 3.0, p.y * 110.0)) * 0.5 + 0.5;
    float pool = exp(-dot(p - vec2(-0.25, 0.35), p - vec2(-0.25, 0.35)) * 0.9);
    float inten = cymIntensity();
    vec3 metal = palette(0.13) * (0.38 + 0.25 * brush) + palette(0.32) * (0.12 + 0.12 * inten) * pool;

    // Standing-wave shimmer: light catches the slope of the vibrating plate.
    // Each note rings the plate in its new mode, so its figure shows in the
    // metal while the sand flows onto it.
    float alive = 1.0 - uSilence;
    float note = cymHit(CYM_NOTE, 0.1) * alive;
    float riser = cymRiser();
    vec3 sh = cymShape(clamp(p, -1.0, 1.0));
    float slope = length(sh.yz) / 25.0;
    float shimmer = slope * drive * (0.55 + 0.45 * sin(uMusicTime * 2.3) + 2.5 * note);
    vec3 noteCol = cymTinted(palette(0.45), palette(0.42 + 0.55 * cymPitch()), note);
    metal += noteCol * 0.10 * shimmer;
    // Antinode haze: where the sand has fled, the plate glows a touch; a
    // riser makes it glow more and more.
    metal += palette(0.6) * (0.025 + 0.09 * riser) * abs(sh.x) * (drive + 0.3 * riser);
    // The kick's ring wave catches the light as it runs across the plate.
    metal += palette(0.55) * 0.14 * cymKickFront(s) * alive;

    // Centre bolt.
    float boltMask = aaFill(length(s) - 0.033);
    vec3 boltCol = palette(0.35) * (0.5 + 0.5 * smoothstep(0.033, 0.0, length(s - vec2(-0.01, 0.012))));
    metal = mix(metal, boltCol, boltMask);

    // Bevel: thin bright rim along the top-left edges.
    float rim = smoothstep(0.004, 0.0, abs(d + 0.004)) * (0.4 + 0.6 * smoothstep(-0.6, 0.6, dot(normalize(s + 1e-4), vec2(-0.6, 0.8))));
    metal += palette(0.7) * 0.25 * rim;

    col = mix(col, metal, inside);
    fragColor = vec4(col, 1.0);
}
