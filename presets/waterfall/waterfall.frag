// Waterfall: the spectrum history as a spectrogram. Flat (the default):
// the newest row along the top, history flowing down. With perspective:
// a plane whose newest row runs along the bottom edge and whose rows
// recede towards a horizon, narrowing and fading with distance. Loud bins
// glow hot, quiet ones are transparent on the desktop.

// The very top of the analysed range is usually empty; stop a bit short.
const float SPAN = 0.93;

// Level of bin u (0..1 across the plane) at age a, shaped for display.
float level(float u, float a) {
    float v = history(u * SPAN, a) * p_intensity * (0.65 + 0.7 * u);
    // A contrast curve: quiet bins drop away, harmonics and peaks stand out.
    return clamp(pow(clamp(v, 0.0, 4.0), 1.5) * 1.4, 0.0, 1.5);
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

    // Age (0 = now .. 1 = ~4 s ago), position across the spectrum u, and
    // a fade for the far end (the oldest quarter melts away).
    float age;
    float u;
    float fw;
    float far;
    bool flatView = p_tilt < 0.02;
    if (flatView) {
        // Classic waterfall: the newest row along the top of the plane,
        // history flowing down.
        age = 1.0 - y;
        u = px.x / W;
        fw = 1.5 / W;
        far = smoothstep(1.0, 0.75, age);
    } else {
        // Ground plane in perspective. Depth z is 1 at the bottom edge and
        // zFar at the top (the far edge looks 1 / zFar as wide); the
        // horizon sits yh plane-heights up. Age follows depth.
        float zFar = 1.0 + 3.0 * p_tilt;
        float yh = zFar / (zFar - 1.0);
        float z = yh / (yh - y);
        age = (z - 1.0) / (zFar - 1.0);
        u = 0.5 + (px.x / W - 0.5) * z;
        fw = 1.5 * z / W;
        // Perspective squeezes old rows into a thin band at the top, so
        // fade by screen height as well as by age.
        far = smoothstep(1.0, 0.55, age) * smoothstep(1.0, 0.75, y) * mix(1.0, 0.55, age);
    }
    // Soft side edges, about 1.5 px wide at every depth.
    float sides = smoothstep(0.0, fw, u) * smoothstep(1.0, 1.0 - fw, u);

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
        // A short ramp: cells are either clear or solid colour, never a
        // wide translucent haze over the wallpaper.
        col = palette(0.34 + 0.64 * h);
        a = smoothstep(0.15, 0.42, heat);
    }
    col = col * shade + vec3(1.0) * max(heat - 1.0, 0.0) * 1.5;

    // "Now": a bright line along the newest row, lit by the current
    // spectrum and pulsing on beats.
    float edgePx = flatView ? top - px.y : px.y;
    float nowLevel = level(u, 0.0);
    float front = clamp(2.0 + 1.5 * nowLevel - edgePx, 0.0, 1.0)
        * (0.35 + 0.65 * clamp(nowLevel, 0.0, 1.0)) * (1.0 + 0.5 * uBeat);
    col = mix(col, mix(palette(0.88), vec3(1.0), 0.45), front);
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
