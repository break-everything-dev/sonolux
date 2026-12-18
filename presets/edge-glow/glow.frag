// Edge Glow, pass 2: light falling inwards from each edge. Each edge lights
// a pixel by its level at the nearest point (from the `levels` pass) with an
// exponential falloff whose reach grows with the level; the four are
// combined like overlapping lights (1 - product of what each lets through),
// so corners do not burn. Pixels beyond the longest reach are transparent
// and cost one comparison.
#include "frame.glsl"

void main() {
    vec2 res = uOutputResolution;
    vec2 px = gl_FragCoord.xy;
    float depth = p_depth * min(res.x, res.y);
    float reach = depth * 4.0;
    vec4 d = vec4(px.y, res.x - px.x, res.y - px.y, px.x);   // bottom, right, top, left
    float nearest = min(min(d.x, d.y), min(d.z, d.w));
    if (nearest > reach) {
        fragColor = vec4(0.0);
        return;
    }

    vec4 u = frameU(px / res);
    float awake = 1.0 - uSilence;
    float drift = uTime * 0.004 * p_drift + uMusicTime * 0.012 * p_drift;
    float through = 1.0;
    vec3 colour = vec3(0.0);
    float weight = 0.0;
    for (int i = 0; i < 4; i++) {
        vec4 lv = texture(levels, vec2(u[i], 0.5));
        float level = mix(p_idle, 1.0, clamp(lv.r, 0.0, 1.5)) * awake;
        float r = depth * (0.5 + 0.9 * min(lv.r, 1.2));
        float g = exp(-1.7 * d[i] / r) * smoothstep(reach, reach * 0.5, d[i]);
        float a = clamp(0.85 * g * level * p_intensity, 0.0, 1.0);
        through *= 1.0 - a;
        // Colour: the palette round the frame, warmed by the slow level.
        vec3 c = palette(u[i] * p_spread + drift + 0.15 * lv.g);
        // A light source: every colour at full brightness, whatever its shade
        // in the palette (deep blues would otherwise look like a weak side).
        c /= max(max(c.r, max(c.g, c.b)), 0.2);
        // A brighter line right at the edge when loud (bloom picks it up).
        c *= 1.0 + 0.35 * lv.r * exp(-d[i] / max(depth * 0.1, 1.0));
        colour += c * a;
        weight += a;
    }
    float alpha = 1.0 - through;
    vec3 rgb = colour / max(weight, 1e-4);
    fragColor = vec4(rgb * alpha, alpha);
}
