// Wave line: the distance from each pixel to the curve (a polyline through
// the curve buffer), shaded as an anti-aliased core with a white-hot
// centre and a soft glow. Measuring distance per pixel, rather than
// extruding a ribbon, keeps sharp zigzags clean: no folds, no spurs.
#include "wave.glsl"

float segDist(vec2 p, vec2 a, vec2 b) {
    vec2 pa = p - a;
    vec2 ba = b - a;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h);
}

// Curve point j in output pixels for a channel.
vec2 curvePoint(int j, int channel, float amp, float W) {
    int i = clamp(j, 0, CURVE_POINTS - 1);
    vec2 v = texelFetch(curve, ivec2(i, 0), 0).rg;
    float y = clamp(channel == 0 ? v.x : v.y, -2.4, 2.4) * amp;
    float x = float(i) / float(CURVE_POINTS - 1) * W;
    return vec2(x, p_position * uOutputResolution.y + y);
}

// Shaded line for one channel at pixel p (premultiplied rgb, alpha).
vec4 shadeChannel(vec2 p, int channel) {
    float W = uOutputResolution.x;
    float amp = curveAmp();
    float hw = coreHalfWidth();
    float glowR = glowRadius();
    float reach = hw + glowR + 1.5;

    float fx = p.x / max(W, 1.0) * float(CURVE_POINTS - 1);
    int stride = curveStride();
    int centre = int(floor(fx / float(stride) + 0.5)) * stride;

    // Early out: this pixel is farther than the glow from every point the
    // search window would visit.
    vec4 mm = texelFetch(range, ivec2(clamp(centre, 0, CURVE_POINTS - 1), 0), 0);
    vec2 lim = channel == 0 ? mm.xy : mm.zw;
    float y0 = p_position * uOutputResolution.y;
    if (p.y < y0 + clamp(lim.x, -2.4, 2.4) * amp - reach
        || p.y > y0 + clamp(lim.y, -2.4, 2.4) * amp + reach) {
        return vec4(0.0);
    }

    int win = curveWindow();
    float d = 1e6;
    vec2 a = curvePoint(centre - win * stride, channel, amp, W);
    for (int s = -win + 1; s <= win; s++) {
        vec2 b = curvePoint(centre + s * stride, channel, amp, W);
        d = min(d, segDist(p, a, b));
        a = b;
    }
    if (d > reach) {
        return vec4(0.0);
    }

    float x = p.x / max(W, 1.0);
    float core = clamp(hw - d + 0.5, 0.0, 1.0);
    float hot = smoothstep(hw + 0.5, 0.0, d);
    vec3 col = palette(lineHue(x, channel));
    vec3 coreCol = mix(col, vec3(1.0), 0.45 * hot * hot) * (1.0 + 0.25 * uBeat);

    float g = 0.0;
    if (glowR > 0.0) {
        float o = max(d - hw, 0.0);
        g = glowFalloff(o, glowR * 0.3) * smoothstep(glowR, 0.0, o);
        g *= (0.3 + 0.55 * uEnergy) * (1.0 + 0.35 * uBeat);
    }
    float rest = mix(1.0, 0.45, uSilence);
    vec3 rgb = (coreCol * core + col * g * (1.0 - core)) * rest;
    float alpha = (core + g * 0.6 * (1.0 - core)) * rest;
    return vec4(rgb, alpha);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    vec4 c = shadeChannel(p, 0);
    if (p_stereo) {
        // Max, like light: where the two lines cross they don't double up.
        c = max(c, shadeChannel(p, 1));
    }
    fragColor = c;
}
