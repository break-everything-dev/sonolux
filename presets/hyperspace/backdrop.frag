// Hyperspace backdrop: deep space with a soft glow at the vanishing point
// that swells with the bass, flares a little at each kick and grows as a
// riser builds, when faint rays of light also start to rush out of it. On
// the desktop only the glow (and the jump ring) is drawn.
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
    vec4 mo = hsState(S_MOTION);
    float build = mo.y;
    float open = mo.z;
    // The kick's flare rises a frame after the hit (the streaks carry the
    // hit itself) and eases out.
    vec4 kick = hsState(S_KICK);
    float flare = kick.b * exp(-kick.r / 0.25) * smoothstep(0.0, 0.08, kick.r);
    vec2 d = s - hsCentre();
    float r = length(d);
    float glow = glowFalloff(r, 0.08 + 0.05 * uBass + 0.05 * flare + 0.08 * build)
               * (0.12 + 0.2 * uBass + 0.25 * flare + 0.3 * build + 0.12 * open);
    glow *= 1.0 - 0.6 * uSilence;
    // The kick that releases a riser is the jump to light speed: a ring of
    // light bursts out of the vanishing point to the edges of the picture.
    float grow = 1.0 - exp(-kick.r / 0.2);
    float ringW = 0.02 + 0.12 * grow;
    float ringX = (r - (0.05 + 2.4 * grow)) / ringW;
    vec3 jump = mix(palette(0.85), vec3(1.0), 0.4) * 0.6 * kick.b * mo.w * exp(-kick.r / 0.3) * exp(-ringX * ringX);
    if (uTransparent > 0.5 || !p_backdrop) {
        // Overlay: only a faint vanishing-point glow, alpha follows light.
        vec3 c = palette(0.75) * glow * 0.6 + jump;
        float a = clamp(max(c.r, max(c.g, c.b)), 0.0, 1.0);
        fragColor = vec4(c, a);
        return;
    }
    vec3 col = mix(palette(0.02), palette(0.12), exp(-r * 1.2) * 0.6);
    // Faint radial "tunnel" haze that grows with a riser and lingers after it.
    float ang = atan(d.y, d.x);
    float rays = noise(vec2(ang * 6.0, 0.0) + vec2(0.0, st.x * 0.3)) * 0.5 + 0.5;
    col += palette(0.5) * (0.12 * build + 0.1 * open) * rays * smoothstep(0.1, 0.8, r) * exp(-r * 0.8);
    col += palette(0.8) * glow + jump;
    col += farStars(d) * (1.0 - 0.5 * uSilence);
    fragColor = vec4(col, 1.0);
}
