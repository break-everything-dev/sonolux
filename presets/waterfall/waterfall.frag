// Waterfall: the spectrum history on a plane seen in perspective. The
// newest row runs along the bottom edge and rows recede towards a horizon
// above the surface; the plane narrows with distance and fades into the
// desktop. Loud bins glow hot, quiet ones are transparent.

// The very top of the analysed range is usually empty; stop a bit short.
const float SPAN = 0.93;

// Level of bin u (0..1 across the plane) at age a, shaped for display.
float level(float u, float a) {
    float v = history(u * SPAN, a) * p_intensity * (0.85 + 0.5 * u);
    return clamp(pow(clamp(v, 0.0, 4.0), 0.85), 0.0, 1.5);
}

void main() {
    vec2 px = gl_FragCoord.xy;
    float W = uResolution.x;
    float top = uResolution.y * p_height;
    bool opaque = uTransparent < 0.5;
    float y = px.y / top;
    if (y > 1.0) {
        fragColor = opaque ? vec4(palette(0.0) * 0.5, 1.0) : vec4(0.0);
        return;
    }

    // Ground-plane projection. Depth z is 1 at the bottom edge and zFar at
    // the top (the far edge looks 1 / zFar as wide); the horizon sits yh
    // plane-heights up. Age follows depth.
    float zFar = 1.0 + 3.0 * p_tilt;
    float yh = zFar / max(zFar - 1.0, 1e-3);
    float z = yh / (yh - y);
    float age = (z - 1.0) / (zFar - 1.0);
    float u = 0.5 + (px.x / W - 0.5) * z;

    // Soft side edges (about 1.5 px wide at every depth) and a fade with
    // distance, so the far end melts away.
    float fw = 1.5 * z / W;
    float sides = smoothstep(0.0, fw, u) * smoothstep(1.0, 1.0 - fw, u);
    float far = (1.0 - smoothstep(0.55, 1.0, age)) * mix(1.0, 0.55, age);

    // Neighbours a few bins either side: they sharpen the harmonics
    // (local contrast) and give the slope for the relief lighting.
    float du = 3.0 / (512.0 * SPAN);
    float v = level(u, age);
    float vl = level(u - du, age);
    float vr = level(u + du, age);
    float ridge = v - 0.5 * (vl + vr);
    float heat = clamp(0.75 * v + 1.3 * ridge, 0.0, 1.2);

    // Relief: light the plane like a landscape, from the front left.
    float shade = 1.0;
    if (p_relief > 0.0) {
        float da = 1.5 / 256.0;
        float ga = level(u, age + da) - level(u, age - da);
        shade = 1.0 + p_relief * clamp(-1.2 * (vr - vl) + 2.0 * ga, -0.5, 0.6);
    }

    // Heat. On the desktop, "dark" means transparent: quiet bins fade out
    // and colours start part-way up the palette, so nothing muddy sits over
    // the wallpaper. Opaque surfaces use the whole gradient.
    float h = clamp(heat, 0.0, 1.0);
    vec3 col;
    float a;
    if (opaque) {
        col = palette(0.03 + 0.95 * h);
        a = 1.0;
    } else {
        col = palette(0.3 + 0.68 * h);
        a = pow(smoothstep(0.12, 0.8, heat), 1.3);
    }
    col = col * shade + vec3(1.0) * max(heat - 1.0, 0.0) * 1.5;

    // Newest row: a fine bright edge along the bottom, pulsing on beats.
    float front = clamp(2.5 - px.y, 0.0, 1.0) * (0.3 + 0.7 * h) * (1.0 + 0.6 * uBeat);
    col = mix(col, mix(palette(0.85), vec3(1.0), 0.4), front);
    a = max(a, front);

    float k = sides * far * mix(1.0, 0.4, uSilence);
    vec3 rgb = col * a * k;
    float alpha = a * k;

    if (opaque) {
        // Window / full-screen: outside the plane, the palette's deepest shade.
        rgb += palette(0.0) * 0.5 * (1.0 - alpha);
        alpha = 1.0;
    }
    fragColor = vec4(rgb, alpha);
}
