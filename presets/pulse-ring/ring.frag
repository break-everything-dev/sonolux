// Ring: four thin luminous outlines in polar form. The live spikes are a
// white-hot line with a coloured glow; behind it three echo layers in
// colours further along the palette trail the music, so a hit rolls out
// like an afterimage. A faint inner corona fills the ring's rim.
#include "halo.glsl"

in vec2 vPx;

// Line of the polar curve R(theta): returns its brightness at this pixel.
// d approximates the distance to the curve, using the slope dR/dtheta.
float polarLine(float r, float R, float dR, float halfW, float glowR, out float glow) {
    // Measure the slope against the curve's own radius: dividing by r
    // instead blows up near the centre and draws faint rays there.
    float d = (r - R) / sqrt(1.0 + (dR * dR) / max(R * R, 1.0));
    float ad = abs(d);
    glow = glowFalloff(max(ad - halfW, 0.0), glowR * 0.3) * smoothstep(glowR, 0.0, ad);
    return clamp(halfW + 0.5 - ad, 0.0, 1.0);
}

void main() {
    float r = length(vPx);
    float R0 = haloRadius();
    float L = haloSpikeLen();
    float alive = 1.0 - uSilence;
    float rest = mix(1.0, 0.45, uSilence);

    // Angle from the top, clockwise, turned by the spin; folded into one
    // half (u: 0 top .. 1 bottom), mirrored left/right.
    float th = atan(vPx.x, vPx.y) - haloSpin();
    th = mod(th + PI, TAU) - PI;
    float u = abs(th) / PI;
    const float N = 256.0;
    float du = 1.0 / N;
    vec4 s = texture(spikes, vec2(sl_texelCoord(u, N), 0.5));
    vec4 sa = texture(spikes, vec2(sl_texelCoord(u - du, N), 0.5));
    vec4 sb = texture(spikes, vec2(sl_texelCoord(u + du, N), 0.5));
    // dR/dtheta per layer: (dS/du) * L / PI.
    vec4 slope = (sb - sa) / (2.0 * du) * L / PI;

    vec3 rgb = vec3(0.0);
    float a = 0.0;

    // Echo layers, back to front: further back = later in the palette,
    // thinner and dimmer, and a little larger so they peek out.
    for (int k = 3; k >= 1; k--) {
        float f = float(k);
        float R = R0 * (1.0 + 0.035 * f) + L * s[k] * (1.0 + 0.08 * f);
        float g;
        float line = polarLine(r, R, slope[k], 0.55, 6.0 + 2.0 * f, g);
        float w = (0.55 - 0.12 * f) * rest;
        vec3 c = palette(haloHue(0.08 + 0.17 * f + 0.6 * u + uTime * 0.01));
        float k1 = (line * 0.9 + g * (0.18 + 0.25 * s[k])) * w;
        rgb += c * k1;
        a += k1 * 0.75;
    }

    // Live spikes: hot core, coloured glow that swells with the level.
    float g0;
    float R = R0 + L * s.r;
    float line = polarLine(r, R, slope.r, 0.9 + 0.5 * uBass, 7.0 + 5.0 * s.r, g0);
    vec3 c0 = palette(haloHue(0.02 + 0.6 * u + uTime * 0.01));
    vec3 hot = mix(c0, vec3(1.0), 0.55 + 0.3 * s.r);
    float glow0 = g0 * (0.25 + 0.5 * s.r) * (1.0 + 0.5 * uBeat) * alive;
    rgb += hot * line * rest + c0 * glow0;
    a += line * rest + glow0 * 0.6;

    // Inner corona: soft light just inside the ring, a little stronger
    // with the bass; it keeps the ring from looking like a wire.
    float inside = clamp((R0 - r) / R0, 0.0, 1.0);
    float corona = exp(-inside * 14.0) * smoothstep(R0 + 1.0, R0 - 1.0, r) * (0.08 + 0.2 * uBass) * rest;
    rgb += palette(haloHue(0.5 + uTime * 0.01)) * corona;
    a += corona * 0.7;

    if (uTransparent < 0.5) {
        // Window / full-screen: a faint coloured haze around the ring.
        float haze = exp(-abs(r - R0) / (R0 * 0.6)) * (0.05 + 0.08 * uEnergy) * rest;
        rgb += palette(haloHue(0.6 + uTime * 0.01)) * haze;
        a += haze;
    }
    fragColor = vec4(rgb, clamp(a, 0.0, 1.0));
}
