// Fractal Bloom: smooth-coloured Julia set with distance-estimated edges.
//
// Exterior: hue from the continuous escape time (n + 1 - log2(log|z|)),
// mapped monotonically through the palette (no banding); brightness from
// the distance estimate, so light hugs the filaments and dust instead of
// filling open areas. Where the hue changes faster than a pixel it fades to
// a local average, so filaments never shimmer. Interior: dark, with faint
// orbit-trap rings.
//
// The drums act here, unsmoothed, so they land on the hit: the kick zooms
// the set outwards and lights its outer rings (while steer.frag bursts it
// into new fractals), the snare flashes the filaments and the halo, hi-hats
// sparkle along the edges. The halo's rings glow with the spectrum: bass in
// the far rings, treble close to the set; each note lights the ring of its
// pitch, so a melody plays across the rings.

// `c` moved towards `tint` by `amount`, keeping its brightness.
vec3 tinted(vec3 c, vec3 tint, float amount) {
    const vec3 lumaW = vec3(0.2126, 0.7152, 0.0722);
    return mix(c, tint * (dot(c, lumaW) / max(dot(tint, lumaW), 1e-3)), amount);
}

vec2 cmul(vec2 a, vec2 b) {
    return vec2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

void main() {
    vec4 st = texelFetch(seed, ivec2(0, 0), 0);
    vec4 ev = texelFetch(seed, ivec2(1, 0), 0);
    float a = (st.r + ev.b) * TAU;
    vec2 e1 = vec2(cos(a), sin(a));
    float punch = p_burst * uKick;
    vec2 c = st.g * (0.5 * e1 - 0.25 * cmul(e1, e1));

    float scale = 1.5 / (st.b * (1.0 + 0.16 * punch));
    vec2 z = rot(st.a) * centered() * scale;
    float ps = 2.0 / uResolution.y * scale;      // pixel size in the complex plane

    int maxIt = clamp(p_detail, 16, 512);
    vec2 dz = vec2(1.0, 0.0);
    float m2 = dot(z, z);
    float trap = 1e9;
    int n = 0;
    bool escaped = false;
    for (int i = 0; i < 512; i++) {
        if (i >= maxIt) {
            break;
        }
        dz = 2.0 * cmul(z, dz);
        z = cmul(z, z) + c;
        m2 = dot(z, z);
        trap = min(trap, abs(m2 - 0.25));
        n = i;
        if (m2 > 1024.0) {
            escaped = true;
            break;
        }
    }

    float nu;
    float dist;
    if (escaped) {
        float lz = 0.5 * log(m2);
        nu = float(n) + 1.0 - log2(max(lz, 1e-6));
        dist = 0.5 * sqrt(m2) * lz / max(length(dz), 1e-12);
    } else {
        nu = float(maxIt);
        dist = 0.0;
    }

    float alive = mix(1.0, 0.55, uSilence);
    float drift = uTime * 0.01 + 0.15 * uMid;

    // Exterior hue from the continuous potential, mapped monotonically
    // (no wrap-around, so no concentric bands): far away sits at the dark
    // start of the palette, the set's surroundings in its bright end.
    float u = clamp(log(1.0 + max(nu, 0.0)) / log(1.0 + float(maxIt)), 0.0, 1.0);
    float hueT = clamp(0.12 + 0.8 * pow(u, 1.3 / p_bands) + 0.06 * sin(drift * TAU), 0.0, 1.0);
    // Where the potential changes faster than a pixel, fall back to a
    // local average instead of aliasing.
    float busy = clamp(fwidth(hueT) * 2.0, 0.0, 1.0);
    vec3 hue = mix(palette(hueT), palette(0.6), busy);
    // Each note tints the set's colours towards its pitch's colour and lets
    // them fade back, keeping their brightness, so a melody shows as
    // colour changes rather than flicker.
    vec3 tint = palette(0.3 + 0.6 * clamp((uNotePitch - 0.33) / 0.29, 0.0, 1.0));
    float tintAmount = 0.8 * min(1.0, 1.6 * uNote);
    hue = tinted(hue, tint, tintAmount);

    // Brightness from the distance estimate (in units of the view), not the
    // iteration count: a soft glow hugs the filaments and the dust, while
    // open areas stay dark even when the set breaks up at the drop.
    // Two-tone halo: the potential's hue close in, the palette's middle
    // (drifting with the mids) further out.
    float view = scale;
    float near = exp(-dist / (0.006 * view));
    float far = exp(-dist / (0.07 * view));
    vec3 haloCol = tinted(palette(clamp(0.3 + 0.25 * (0.5 + 0.5 * sin(drift * TAU * 0.7 + 1.0)), 0.0, 1.0)), tint, tintAmount);
    // The rings around the set follow the spectrum: far out the bass, close
    // in the treble, so a note lights its own ring.
    float ringX = mix(0.06, 0.85, u);
    float level = spectrum(ringX);
    float noteRing = uNote * exp(-pow((ringX - uNotePitch) / 0.03, 2.0));
    float bands = 0.6 + 1.8 * level * level;
    vec3 ext = palette(0.0) * 0.5
             + (hue * near * 0.65 + haloCol * far * 0.35 * (1.0 + 2.0 * punch)) * bands * (1.0 + 2.5 * uSnare);
    // The ring at the note's pitch lights in that pitch's colour, whatever
    // the halo's brightness.
    ext += mix(palette(0.3 + 0.6 * clamp((uNotePitch - 0.33) / 0.29, 0.0, 1.0)), vec3(1.0), 0.25) * noteRing * far * 0.5;

    // Edge light from the distance estimate (pixel-relative, so it is a
    // crisp line at any zoom), brighter with treble, warmer with the bass.
    // Once c leaves the cardioid the set is dust, denser than the pixels:
    // dim the edge light there so the cloud sparkles instead of filling in.
    float dust = 1.0 - 0.4 * smoothstep(1.025, 1.06, st.g);
    float edge = exp(-dist / (ps * (1.6 + 1.2 * uTreble))) * dust;
    vec3 edgeCol = tinted(mix(palette(0.85), vec3(1.0), 0.3), tint, tintAmount);
    ext += edgeCol * edge * (0.35 + 0.3 * uTreble + 0.25 * uBass + 1.8 * uSnare);
    // Hi-hats: a few edge pixels glint, a different few on each hit.
    float glint = step(0.93, hash12(floor(gl_FragCoord.xy * 0.5) + floor(uTime * 24.0) * 7.31));
    ext += vec3(1.0) * glint * smoothstep(0.1, 0.6, edge) * uHat * 1.6;

    // Interior: dark (palette start) with faint orbit-trap rings that pulse
    // gently with the energy.
    float petal = smoothstep(0.0, 0.5, sqrt(trap));
    vec3 inner = palette(0.0) * 0.6
               + palette(0.35 + 0.3 * petal) * (0.015 + 0.07 * (1.0 - petal)) * (0.6 + 0.7 * uEnergy);

    // Coverage of the set within this pixel (distance estimate, ~1px ramp).
    float cover = escaped ? 1.0 - smoothstep(0.0, ps * 1.2, dist) : 1.0;
    // Pixels of the set's edge take the edge light instead of flat interior.
    vec3 setCol = escaped ? edgeCol * (0.5 + 0.3 * uTreble + 0.8 * uSnare) * dust : inner;
    vec3 col = mix(ext, setCol, cover);

    col *= alive;
    fragColor = vec4(col, 1.0);
}
