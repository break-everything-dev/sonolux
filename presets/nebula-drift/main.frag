// Nebula Drift, composite. Gas density becomes colour through the palette:
// thin wisps take its deep tones, dense clouds its bright ones, and hot,
// freshly injected gas glows brightest. A larger, dimmer, counter-rotated
// echo of the gas adds a distant layer, and faint stars twinkle with the
// treble behind it all.
#include "nebula.glsl"

float stars(vec2 p) {
    vec2 g = p * 42.0;
    vec2 cell = floor(g);
    vec2 h = hash22(cell);
    vec2 d = g - cell - (0.2 + 0.6 * h);
    float b = hash12(cell + 17.0);
    float star = exp(-dot(d, d) * 90.0) * step(0.86, b);
    float twinkle = 0.55 + 0.45 * sin(uTime * (1.5 + 3.0 * h.x) + 20.0 * h.y);
    return star * twinkle * (0.25 + 0.75 * b);
}

void main() {
    vec2 p = centered(vUv);
    vec3 s = texture(smoke, vUv).rgb;

    // Echo: the same gas seen further away and turned.
    vec2 pe = rot(0.6 + 0.02 * uTime) * p * 0.68;
    vec3 echo = texture(smoke, toUv(pe)).rgb;

    float d = s.r + 0.3 * echo.r;
    float tint = (s.g + 0.3 * echo.g) / max(d, 1e-3);
    float heat = s.b;

    // Density -> 0..1 level with a soft shoulder.
    float level = 1.0 - exp(-d * 2.2);
    // Palette position: thin gas takes the lower-middle of the gradient,
    // dense gas its bright end, hot gas a lift, and each stream its own tint
    // offset. Brightness ramps from zero separately, so palettes that do not
    // start dark still sit on a dark sky.
    float tc = 0.2 + 0.62 * level + 0.16 * (1.0 - exp(-heat * 1.5))
        + clamp(tint, -0.2, 0.2) * smoothstep(0.1, 0.5, level);
    vec3 gas = palette(clamp(tc, 0.0, 1.0)) * smoothstep(0.0, 0.45, level) * (0.55 + 0.65 * level);

    // Backdrop: a dark wash of the palette's deep tone, lighter in the middle.
    float r = length(p);
    vec3 deep = palette(0.15);
    deep *= 0.03 / max(luma(deep), 0.01);
    vec3 col = deep * mix(1.6, 0.4, smoothstep(0.0, 1.6, r)) + gas;

    float tw = p_stars * (0.25 + 0.9 * uTreble) * mix(1.0, 0.5, uSilence);
    vec3 starCol = mix(vec3(1.0), palette(0.9), 0.3);
    col += starCol * stars(p) * tw * (1.0 - smoothstep(0.05, 0.4, level));
    fragColor = vec4(col, 1.0);
}
