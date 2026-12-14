// Galaxy backdrop: deep space with faint distant stars, the unresolved light
// of the disk, the gas clouds and the glowing bulge.
#include "galaxy.glsl"

// Sparse background stars: at most one per grid cell, kept away from the
// cell edges so a single lookup suffices.
float bgStars(vec2 frag) {
    float cell = 9.0 * galPx();
    vec2 c = floor(frag / cell);
    if (hash12(c + 7.3) > 0.16) {
        return 0.0;
    }
    vec2 pos = (c + 0.25 + 0.5 * hash22(c + 31.7)) * cell;
    float d2 = dot(frag - pos, frag - pos);
    float b = pow(hash12(c + 2.1), 3.0);
    return exp(-d2 / (0.8 * galPx() * galPx() + 0.2)) * (0.03 + 0.3 * b);
}

void main() {
    vec2 uv = gl_FragCoord.xy / uResolution;
    vec2 s = centered();
    vec3 col = palette(0.04) * 0.55;
    // A faint, broad haze around the galaxy.
    col += palette(0.18) * 0.06 * exp(-dot(s, s) * 0.6);
    col += mix(palette(0.85), vec3(1.0), 0.5) * bgStars(gl_FragCoord.xy) * mix(1.0, 0.7, uSilence);

    // Unresolved disk light from the galaxy plane.
    vec2 g = galPlane(s);
    float r = length(g);
    float disk = exp(-r / 0.26) * 0.24 + exp(-r / 0.7) * 0.07;
    float level = mix(1.0, 0.7, uSilence) * (0.75 + 0.5 * uEnergy);
    // Cool, blue disk light outside; warm towards the core.
    col += mix(palette(0.45), palette(0.86), exp(-r / 0.18)) * disk * level;

    // Beat ring travelling out through the disk.
    col += palette(0.62) * galRing(r) * 0.35 * exp(-r / 0.7) * p_core;

    // Gas clouds (half-resolution buffer, already soft).
    col += texture(gas, uv).rgb * 1.2;

    // Bulge: a soft warm glow that swells with the bass and flares on beats.
    vec3 c0 = galProject(vec3(0.0));
    vec2 dc = s - c0.xy;
    dc.y /= mix(1.0, 0.82, sin(galTilt()));
    float d = length(dc);
    float pulse = galFlare();
    float k = p_core * mix(1.0, 0.5, uSilence);
    float glow = exp(-d / 0.03) * (0.9 + 0.6 * uBass + 0.6 * pulse)
               + exp(-d / 0.11) * (0.2 + 0.2 * uBass + 0.2 * pulse)
               + glowFalloff(d, 0.14 + 0.06 * uBass + 0.04 * pulse) * (0.05 + 0.08 * uBass + 0.05 * pulse);
    col += mix(palette(0.92), vec3(1.0), 0.3) * glow * k;

    fragColor = vec4(col, 1.0);
}
