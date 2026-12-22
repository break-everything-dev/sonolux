// Warp Bloom, composite. The trails with a prism-like radial colour
// separation (red sampled a little inside, blue a little outside: more
// when the music is loud, flaring with each kick, widening as a riser
// builds and after a drop), rolled off on the brightest channel so dense
// light stays saturated, over a faint dark tint of the palette.
#include "warp.glsl"
#include "music.glsl"

void main() {
    vec2 p = centered(vUv);
    vec4 rs = musicAt(T_RISER);
    float kick = hitEnv(musicAt(T_KICK), 0.15);
    float ca = p_dispersion * (0.006 + 0.01 * uEnergy + 0.008 * kick + 0.02 * riserWind(rs) + 0.006 * dropOpen(rs));
    vec3 light;
    light.r = texture(trail, toUv(p * (1.0 - ca))).r;
    light.g = texture(trail, vUv).g;
    light.b = texture(trail, toUv(p * (1.0 + ca))).b;

    float m = max(max(light.r, light.g), light.b);
    float mapped = 1.0 - exp(-m * 1.3);
    vec3 col = light * (mapped / max(m, 1e-4)) * 1.1;
    col = mix(col, vec3(mapped), smoothstep(2.5, 7.0, m) * 0.25);
    // A little extra saturation, once, so overlaps read as colour.
    col = max(mix(vec3(luma(col)), col, 1.3), 0.0);

    vec3 deep = palette(0.15);
    deep *= 0.025 / max(luma(deep), 0.01);
    col += deep * (1.2 - 0.6 * length(p));
    fragColor = vec4(col, 1.0);
}
