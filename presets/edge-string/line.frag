// Edge String, pass 3: the line, displaced inwards and outwards by the
// string's shape, shaded as an anti-aliased core with a glow. Its distance
// is divided by the slope's length so steep waves keep their thickness.
// Excited parts glow brighter; drum glints flash white, a note lights the
// top edge in its colour (by where it is, so by pitch), and each kick
// brightens the whole line a moment. Quiet music (a soft pad) makes the
// frame breathe gently with its level. A riser pulls the string taut: a
// fine ripple runs round the frame, growing and quickening, and the line
// thickens and brightens; after a drop the colours shift and the line
// stays a little brighter. Pixels beyond the line's reach return at once.
#include "string.glsl"

// The riser's hum at t: a fine ripple running round the frame, a second,
// finer one joining as the string tightens. Both travel at about the same
// speed, so the hum flows smoothly rather than flickering in place.
float hum(float t, float tension, float phase) {
    return tension * (sin(TAU * 56.0 * t - phase)
        + 0.5 * tension * sin(TAU * 91.0 * t - 2.0 * phase + 1.3));
}

void main() {
    vec2 res = uOutputResolution;
    vec2 px = gl_FragCoord.xy;
    float k = res.y / 1080.0;
    float shortSide = min(res.x, res.y);
    float inset = p_inset * shortSide;
    float swing = p_amplitude * 0.03 * shortSide;
    vec4 rs = musicAt(S_RISER);
    float tension = riserTension(rs);
    float open = dropOpen(rs);
    float glowR = (3.0 + 7.0 * p_glow) * k * (1.0 + 0.6 * tension + 0.3 * open);
    vec4 e = edgeNearest(px, res);
    if (e.x > inset + 2.5 * swing + 5.0 * glowR) {
        fragColor = vec4(0.0);
        return;
    }
    float perimeter = edgePerimeter(res);
    float humAmp = 0.35 * p_shimmer * (1.0 - uSilence);
    float ds = 3.0 / perimeter;
    vec4 w = texture(wire, vec2(e.y, 0.5));
    float h = clamp(w.r + humAmp * hum(e.y, tension, rs.a), -2.5, 2.5);
    float h1 = texture(wire, vec2(e.y + ds, 0.5)).r + humAmp * hum(e.y + ds, tension, rs.a);
    float h0 = texture(wire, vec2(e.y - ds, 0.5)).r + humAmp * hum(e.y - ds, tension, rs.a);
    float slope = (h1 - h0) * swing / 6.0;
    float d = abs(e.x - inset - h * swing) / sqrt(1.0 + slope * slope);

    float light = clamp(w.b, 0.0, 1.0);
    float noteLight = clamp(w.a, 0.0, 1.0);
    float kickGlow = hitEnv(musicAt(S_KICK), 0.15);
    // Breathing: the level of quiet music, such as a soft pad; in louder
    // music the hits take over.
    float breath = smoothstep(0.0, 0.2, uEnergy) * (1.0 - smoothstep(0.3, 0.6, uEnergy));
    float hw = 0.5 * p_thickness * k * (1.0 + 0.6 * light + 1.0 * noteLight + 0.5 * tension + 0.35 * open
        + 0.3 * breath);
    float core = 1.0 - smoothstep(hw - 0.5, hw + 0.75, d);
    float glow = exp(-d / glowR) * p_glow;

    float excited = clamp(abs(h) * 1.5, 0.0, 1.0);
    float x = clamp(px.x / res.x, 0.0, 1.0);
    float side = mix(uEnergyL, uEnergyR, smoothstep(0.0, 1.0, x));
    float level = (0.3 + 0.2 * uEnergy + 0.3 * breath + 0.8 * excited + 0.2 * side + 0.5 * kickGlow
        + 0.9 * light + 1.2 * noteLight + 0.5 * tension + 0.3 * open) * mix(1.0, 0.6, uSilence);
    float a = clamp((core + 0.45 * glow) * level, 0.0, 1.0);
    vec3 c = palette(e.y + 0.4 * excited + 0.01 * uTime + 0.5 * open);
    c /= max(max(c.r, max(c.g, c.b)), 0.2);
    // A note's light is in its colour, by where it is along the top edge
    // (notes light nothing else).
    vec3 key = keyColour(x);
    key /= max(max(key.r, max(key.g, key.b)), 0.2);
    c = mix(c, key, 0.85 * noteLight);
    c = mix(c, vec3(1.0), 0.6 * light + 0.25 * tension);
    fragColor = vec4(c * a, a);
}
