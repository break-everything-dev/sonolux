// Retro Plasma: a classic sum-of-sines plasma made of three layers, each
// driven by its own part of the spectrum, then lit as a glossy liquid
// surface. The plasma value picks the colour (cycling through the palette
// like old-school colour cycling) and also serves as a height field whose
// slopes catch a moving light.
//   bass   -> slow, wide circular waves from two wandering centres (weight)
//   mids   -> rotating plane-wave interference (shape)
//   treble -> fine ripples (detail and sparkle)
//   beat   -> an eased swell of the highlights

// The three wave layers at p (centred coordinates) and music time t.
float bassLayer(vec2 p, float t) {
    vec2 c1 = vec2(0.9 * sin(0.31 * t), 0.5 * cos(0.23 * t));
    vec2 c2 = vec2(1.0 * cos(0.19 * t + 2.0), 0.6 * sin(0.27 * t + 1.0));
    return 0.5 * (sin(length(p - c1) * 4.0 - 1.3 * t) + sin(length(p - c2) * 3.3 - 1.1 * t + 1.0));
}

float midLayer(vec2 p, float t) {
    vec2 d1 = vec2(cos(0.17 * t), sin(0.17 * t));
    vec2 d2 = vec2(cos(0.13 * t + 2.0), sin(0.13 * t + 2.0));
    float a = sin(dot(p, d1) * 5.0 + 1.7 * t) * cos(dot(p, d2) * 4.2 - 1.2 * t);
    float b = sin(p.x * p.y * 3.0 + 0.9 * t);
    return 0.7 * a + 0.3 * b;
}

float trebleLayer(vec2 p, float t) {
    return sin(p.x * 9.0 + 1.5 * sin(p.y * 4.0 + 2.3 * t) + 2.6 * t)
        * sin(p.y * 8.0 + 1.5 * sin(p.x * 3.0 - 1.9 * t) - 1.4 * t);
}

// Layer weights from the bands; never fully zero so the surface stays alive.
vec3 weights() {
    float calm = 1.0 - 0.5 * uSilence;
    return vec3(0.55 + 0.75 * uBass, 0.25 + 0.85 * uMid, 0.03 + 0.3 * uTreble) * calm;
}

// The weights set the *mix* of the layers; the overall amplitude (which
// sets how many colour bands appear, i.e. the cell size) is normalised and
// may grow by at most 1.3x with the energy, so loud passages stay readable
// instead of shrinking into busy stripes.
float plasma(vec2 p, float t, vec3 w) {
    // A gentle domain warp keeps the sines from looking mechanical.
    p += 0.15 * vec2(sin(p.y * 1.7 + 0.4 * t), cos(p.x * 1.3 - 0.3 * t));
    float v = w.x * bassLayer(p, t) + w.y * midLayer(p, t) + w.z * trebleLayer(p, t);
    return v / (w.x + w.y + w.z) * mix(1.0, 1.3, uEnergy);
}

// Palette position for a plasma value: a smoothed triangle wave walks the
// gradient evenly up and back down (so palettes that do not wrap never jump
// from their dark end to their bright end), `bands` times per unit.
float colourIndex(float h, float phase) {
    float x = fract(0.5 * p_bands * h + phase);
    return 1.0 - abs(2.0 * x - 1.0);
}

void main() {
    vec2 p = centered() * (1.2 * p_scale);
    float t = 0.7 * uMusicTime * p_speed;
    vec3 w = weights();
    // The beat nudges the colour cycle forward a touch (an eased pulse).
    // Energy also speeds up the colour cycling (hue speed, not frequency).
    float phase = 0.11 * t + 0.03 * uMusicTime * uEnergy + 0.02 * uTime + 0.05 * uBeat;

    // The colour index doubles as the height of a glossy surface: every
    // colour band becomes a rounded ridge with its own highlight, like
    // ribbon candy. Slopes by finite differences over ~1.5 px.
    float e = 3.0 * p_scale / uResolution.y;
    float h = plasma(p, t, w);
    // Colour walks the gradient linearly; the height is the same index
    // eased, so ridges and valleys are rounded.
    float ci = colourIndex(h, phase);
    float hz = smoothstep(0.0, 1.0, ci);
    float hx = smoothstep(0.0, 1.0, colourIndex(plasma(p + vec2(e, 0.0), t, w), phase));
    float hy = smoothstep(0.0, 1.0, colourIndex(plasma(p + vec2(0.0, e), t, w), phase));
    vec2 grad = vec2(hx - hz, hy - hz) / e;

    // Base colours stay a little below the bloom threshold so only the glints
    // glow; the bright end of the palette is kept for the ridge tops.
    vec3 base = palette(mix(0.08, 0.94, ci)) * 0.86;

    vec3 n = normalize(vec3(-grad * 0.06, 1.0));
    vec3 l = normalize(vec3(cos(0.21 * t + 1.0), sin(0.17 * t), 1.0));
    vec3 hv = normalize(l + vec3(0.0, 0.0, 1.0));
    float diff = 0.5 + 0.5 * max(dot(n, l), 0.0);
    float spec = pow(max(dot(n, hv), 0.0), 110.0);
    float fres = pow(1.0 - max(n.z, 0.0), 3.0);
    // Reflected "sky": the palette's bright end, tilted by the normal.
    vec3 sky = palette(clamp(0.78 + 0.2 * n.y, 0.0, 1.0));
    // Valleys between bands sit in soft shadow, which gives depth.
    // Energy drives contrast: deeper valleys when the music is loud.
    float occlusion = mix(0.62 - 0.15 * uEnergy, 1.0, smoothstep(0.0, 0.45, hz));

    float g = p_gloss;
    vec3 col = base * mix(1.0, diff * occlusion, g);
    col += sky * fres * 0.7 * g;
    vec3 glint = mix(vec3(1.0), palette(0.95), 0.3);
    col += glint * spec * (0.6 + 0.7 * uBeat + 0.4 * uEnergy) * g;
    // Calm passages glow softly; loud ones get their full brightness.
    col *= (0.78 + 0.32 * uEnergy) * mix(1.0, 0.55, uSilence);
    fragColor = vec4(col, 1.0);
}
