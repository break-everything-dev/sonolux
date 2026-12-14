// Hyperspace backdrop (window / full-screen only): deep space with a soft
// glow at the vanishing point that swells with the bass and the warp.
#include "hyperspace.glsl"

// A faint field of distant stars that drifts slowly outwards (two layers
// that zoom and cross-fade), so quiet passages are never just black.
vec3 farStars(vec2 d) {
    vec3 acc = vec3(0.0);
    float pxUnit = 2.0 / uResolution.y;          // one pixel in screen units
    for (int i = 0; i < 2; i++) {
        float ph = fract(uMusicTime * 0.035 + 0.5 * float(i));
        float zoom = exp2(ph);
        float density = 22.0 / zoom;
        vec2 p = d * density + float(i) * 17.31;
        vec2 cell = floor(p);
        vec2 c = cell + 0.2 + 0.6 * hash22(cell);
        float h = hash12(cell + 7.1);
        float r = 0.8 * pxUnit * density;        // ~0.8 px, in cell units
        vec2 o = p - c;
        float star = exp(-dot(o, o) / (r * r)) * step(0.8, h) * (0.35 + 0.65 * fract(h * 37.0));
        acc += palette(0.7 + 0.25 * fract(h * 13.0)) * star * sin(PI * ph);
    }
    return acc * 0.8;
}

void main() {
    vec2 s = centered();
    vec4 st = hsFlight();
    vec2 d = s - hsCentre();
    float r = length(d);
    float warp = st.b;
    float glow = glowFalloff(r, 0.08 + 0.05 * uBass + 0.1 * warp) * (0.12 + 0.2 * uBass + 0.35 * warp);
    glow *= 1.0 - 0.6 * uSilence;
    if (uTransparent > 0.5 || !p_backdrop) {
        // Overlay: only a faint vanishing-point glow, alpha follows light.
        vec3 c = palette(0.75) * glow * 0.6;
        float a = clamp(max(c.r, max(c.g, c.b)), 0.0, 1.0);
        fragColor = vec4(c, a);
        return;
    }
    vec3 col = mix(palette(0.02), palette(0.12), exp(-r * 1.2) * 0.6);
    // Faint radial "tunnel" haze that only shows at warp.
    float ang = atan(d.y, d.x);
    float rays = noise(vec2(ang * 6.0, 0.0) + vec2(0.0, st.r * 0.3)) * 0.5 + 0.5;
    col += palette(0.5) * 0.06 * warp * rays * smoothstep(0.1, 0.8, r) * exp(-r * 0.8);
    col += palette(0.8) * glow;
    col += farStars(d) * (1.0 - 0.5 * uSilence);
    fragColor = vec4(col, 1.0);
}
