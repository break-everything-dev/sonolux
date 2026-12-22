// Warp Bloom, feedback pass. Last frame's light is pulled through a warp
// field and faded, so everything bright leaves a bending trail. The music
// plays the field:
// * each kick blooms it outward from a new spot (the trails burst out in a
//   ring) and hands the field to the next of its four shapes (a breathing
//   zoom with a radial ripple, a vortex, a lattice of eddies, a pull
//   towards a point), which carries the trails until the next kick;
// * each snare twists it hard round the middle (two bars one way, two
//   the other) while the lines turn a notch;
// * each hi-hat shivers it finely;
// * each note pinches the two light lines together where its pitch sits
//   along them, like a finger on a string, and lights that spot in a
//   colour of its pitch (music.frag also tilts the lines by its pitch);
// * a riser coils it into a tightening spiral that draws the light in,
//   with longer trails and growing colour fringes, spinning faster the
//   longer it builds, until the drop's first kick blows it all outward.
// Between hits the field only carries the trails, gently in quiet music,
// and once the drums stop it settles into the breathing ripple.
// A stereo waveform, drawn as the two light lines, is torn into ribbons of
// light by the field.
#include "warp.glsl"
#include "music.glsl"

// The four shapes of the field, at unit strength: light at p moves by the
// returned displacement per 1/60 s. `h` (0..1) varies each one from kick
// to kick: the ripple's phase, the vortex's direction, the eddies' layout,
// the point it pulls towards.
vec2 fieldShape(int k, vec2 p, float t, float h) {
    float r = length(p);
    if (k == 0) {
        return p * (0.016 + 0.014 * sin(r * 9.0 - 2.0 * t + h * TAU));
    }
    if (k == 1) {
        return (h < 0.5 ? 1.0 : -1.0) * vec2(-p.y, p.x) * 0.06 / (0.25 + r);
    }
    if (k == 2) {
        return 0.028 * vec2(sin(p.y * 5.0 + 1.3 * t + h * TAU), sin(p.x * 5.0 - 1.1 * t + h * 17.0));
    }
    vec2 c = (hash22(vec2(h * 97.0, 1.7)) * 2.0 - 1.0) * vec2(0.6 * uAspect, 0.45);
    return -(p - c) * 0.02;
}

void main() {
    float dt = frameScale();
    float t = uMusicTime;
    float alive = 1.0 - uSilence;
    vec2 p = centered(vUv);
    float r = length(p);

    vec4 kick = musicAt(T_KICK);
    vec4 snare = musicAt(T_SNARE);
    vec4 hat = musicAt(T_HAT);
    vec4 rs = musicAt(T_RISER);
    float angle = lineAngle();
    float wind = riserWind(rs) * alive;
    float rush = riserRush(rs);
    float open = dropOpen(rs);
    float boom = dropBoom(rs);

    // The shape the last kick chose, taking over from the one before in
    // a quarter of a second. Once the drums stop it settles back into the
    // breathing zoom (the shape before the first kick), so the trails
    // shimmer instead of freezing into one smear.
    int k1 = int(mod(kick.a, 4.0));
    int k0 = int(mod(kick.a + 3.0, 4.0));
    float h1 = hash11(kick.a * 1.37 + 0.5);
    float h0 = hash11((kick.a - 1.0) * 1.37 + 0.5);
    float handover = smoothstep(0.0, 0.25, kick.r);
    // It carries the trails harder in loud music, and relaxes within a
    // second or two once the drums stop, so a quiet melody plays on
    // calm lines.
    float drums = exp(-kick.r / 0.8);
    float carry = p_warp * (0.15 + 0.55 * uEnergy) * mix(0.15, 1.0, drums) * mix(1.0, 0.3, uSilence) * (1.0 - 0.6 * wind);
    vec2 played = mix(fieldShape(k0, p, t, h0), fieldShape(k1, p, t, h1), handover);
    vec2 d = mix(fieldShape(0, p, t, 0.0), played, drums) * carry;
    float pullW = ((k1 == 3 ? handover : 0.0) + (k0 == 3 ? 1.0 - handover : 0.0)) * drums;
    // A little curl, so the field is never perfectly straight: each kick
    // moves it on, and it fades with the drums.
    d += 0.008 * p_warp * mix(0.2, 1.0, drums) * curl(p * 1.4 + vec2(0.05 * t, -0.04 * t) + kick.a * vec2(0.37, 0.23));

    // Kick: a bloom from this kick's spot, the whole field pushed outward
    // with a shock front racing out ahead. The drop's first kick blooms
    // the hardest, and drops bloom bigger for a while after.
    vec2 pk = p - bloomCentre(kick.a);
    float rk = length(pk);
    float big = (1.0 + 0.35 * open + 2.0 * boom) * p_warp;
    float fr = (rk - 0.1 - 2.4 * kick.r) / 0.16;
    float front = exp(-fr * fr) * kick.b * exp(-kick.r / 0.3);
    d += (pk * 0.055 * hitEnv(kick, 0.14) + pk / max(rk, 1e-3) * 0.025 * front) * big;

    // Snare: a twist round the middle, strongest near it.
    d += snareDir(snare) * vec2(-p.y, p.x) * 0.075 / (0.3 + r) * hitEnv(snare, 0.22) * p_warp;

    // Hi-hat: a fine shiver.
    float hatEnv = hitEnv(hat, 0.07);
    d += 0.006 * hatEnv * vec2(sin(p.y * 23.0 + hat.a * 2.1), sin(p.x * 23.0 - hat.a * 1.7));

    // Notes: each of the last four pinches the lines (and the light near
    // them) towards their middle line where its pitch sits along them.
    vec2 q = toLines(p, angle);
    float x = clamp(q.x / (2.2 * outAspect()) + 0.5, 0.0, 1.0);
    float pinch = 0.0;
    vec3 tint = vec3(0.0);
    for (int i = 0; i < NOTE_SLOTS; i++) {
        vec4 n = musicAt(T_NOTES + i);
        float env = n.b * exp(-n.g / 0.15);
        float u = (x - keyX(n.r)) / 0.045;
        float g = exp(-u * u) * env;
        pinch += g;
        tint += palette(noteHue(n.r)) * g;
    }
    pinch = min(pinch, 1.2);
    d += fromLines(vec2(0.0, -q.y * 0.03 * pinch * smoothstep(0.7, 0.1, abs(q.y))), angle);

    // Riser: a spiral that tightens and draws the light in, spinning
    // faster the longer the riser goes on.
    d += wind * p_warp * (vec2(-p.y, p.x) * 0.032 * (1.0 + 2.5 * rush) / (0.3 + r) - p * 0.009);

    vec2 uv = toUv(p - d * dt);
    // One filtered tap: the trails stay crisp streaks of light, not smoke.
    vec3 prev = texture(trail, uv).rgb;
    // A riser's draw pulls in from beyond the edges: bring in darkness
    // there rather than mirrored copies of the picture.
    float beyond = max(abs(uv.x - 0.5), abs(uv.y - 0.5)) - 0.5;
    prev *= 1.0 - wind * smoothstep(0.0, 0.02, beyond);
    // Trails linger longer as a riser builds and a little shorter without
    // drums, so a melody plays on crisp lines; the drop clears them fast,
    // so it lands on a clear picture.
    float halfLife = mix(0.12, 1.0, p_trails * p_trails) * mix(0.75, 1.0, drums) * (1.0 + 0.4 * wind)
                   * (1.0 - 0.65 * min(boom * 2.5, 1.0));
    // Decay towards black: proportionally, plus a small constant amount.
    // The constant part clears the faint haze that old trails leave (so the
    // light has dark space to glow against) and, because it takes the same
    // from every channel, it pulls overlapping cyan and orange apart again
    // instead of letting them settle into beige.
    prev *= exp2(-uDelta / halfLife);
    prev = max(prev - 0.0014 * dt, 0.0);
    // Where the field converges (the pull, the riser's draw) it would pile
    // the light up into a white blob; dim it by the squeeze instead.
    float squeeze = 2.0 * (0.02 * pullW * carry + 0.009 * wind * p_warp);
    prev *= max(1.0 - squeeze * dt, 0.5);

    // Stereo waveform: two lines, left above and right below.
    float taper = smoothstep(0.0, 0.15, x) * smoothstep(1.0, 0.85, x);
    // Line width in screen units, so the look does not depend on the
    // resolution. Below about a pixel the line is widened to stay smooth
    // and dimmed by the same factor, which keeps the light it adds constant.
    const float W0 = 0.0055;
    float w = max(W0, 2.4 / uResolution.y);
    float amp = 0.22 * (0.5 + 0.5 * uEnergy) * taper;
    float bend = 0.2 * pinch * taper;
    float dl = (q.y - LINE_GAP + bend - amp * waveL(x)) / w;
    float dr = (q.y + LINE_GAP - bend - amp * waveR(x)) / w;
    // Brighter as a riser builds, so the lines (and the notes on them)
    // stay clear through the swirl.
    float level = 0.5 * (0.45 + uEnergy) * alive * (W0 / w) * (1.0 + 0.3 * hitEnv(kick, 0.12) + 0.6 * wind);
    // The lines take contrasting colours from the palette's bright half
    // (with the default palette: cyan above, red below, now and then gold;
    // after a drop, gold below for a while).
    float hl = 0.5 + 0.04 * sin(0.05 * uTime + 0.02 * t);
    float swing = 0.5 + 0.5 * sin(0.04 * uTime + 0.03 * t + 2.0);
    float hr = mix(0.78, 0.98, max(swing * swing * swing, 0.85 * smoothstep(0.0, 0.5, open)));
    vec3 cl = palette(hl);
    vec3 cr = palette(hr);
    // A pinched spot lights up and takes its note's colour at the line's
    // brightness, so a melody plays along the lines key by key.
    float lit = min(pinch, 1.0);
    vec3 noteCol = tint / max(pinch, 1e-3);
    cl = mix(cl, noteCol * (luma(cl) / max(luma(noteCol), 1e-3)), 0.7 * lit) * (1.0 + 2.2 * lit);
    cr = mix(cr, noteCol * (luma(cr) / max(luma(noteCol), 1e-3)), 0.7 * lit) * (1.0 + 2.2 * lit);
    vec3 light = cl * exp(-dl * dl) * level + cr * exp(-dr * dr) * level;

    // New light replaces rather than adds where it is brighter than a trail
    // of another colour, so crossing lines keep their hue instead of
    // averaging with the trail beneath into grey.
    vec3 fresh = light * dt;
    float over = smoothstep(0.0, 0.5, luma(fresh) / max(luma(prev), 1e-3) - 0.5);
    vec3 col = clamp(prev * (1.0 - 0.6 * over) + fresh, 0.0, 8.0);
    fragColor = vec4(col, 1.0);
}
