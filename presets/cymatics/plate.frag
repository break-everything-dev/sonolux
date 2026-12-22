// Cymatics plate state, one pass over 8 texels (each texel runs the same
// update and keeps its own part):
//   0: current mode, previous mode, morph 0..1, seconds held
//   1: candidate mode (loudest tone), seconds it has led, smoothed drive,
//      slow intensity
//   2, 3, 4: kick, snare, hi-hat: pulse last frame, seconds since the last
//      hit, its strength, hits so far
//   5: note: pulse last frame, seconds since the last note, its strength,
//      its pitch (spectrum x)
//   6: drums envelope, riser build 0..1, drop 0..1, riser steps taken
//   7: morph rate (1 / seconds), -, -, -
//
// Each note picks the mode for its pitch, so every key re-forms the figure
// (a different key, a different figure). Without notes the loudest tone
// picks it, slowly, so chords do not flicker. A riser climbs to ever more
// intricate modes step by step; the drop's first kick throws the sand into
// a new figure.
#include "cymatics.glsl"

// Spectrum x of the most prominent tonal peak between ~90 Hz and ~5 kHz;
// returns (x, prominence).
vec2 dominantTone() {
    const int N = 64;
    float best = -1.0;
    float bestX = 0.4;
    float prev = spectrum(0.17);
    float cur = spectrum(0.17 + 0.65 / float(N));
    for (int i = 1; i < N - 1; i++) {
        float x = 0.17 + 0.65 * float(i) / float(N);
        float next = spectrum(x + 0.65 / float(N));
        // Prefer sharp peaks (tones) over broad noise.
        float score = cur + 1.5 * (cur - 0.5 * (prev + next));
        if (score > best) {
            best = score;
            bestX = x;
        }
        prev = cur;
        cur = next;
    }
    return vec2(bestX, best);
}

int nearestMode(float x) {
    int best = 0;
    float bd = 1e9;
    for (int k = 0; k < CYM_MODES; k++) {
        float d = abs(cymModeX(k) - x);
        if (d < bd) {
            bd = d;
            best = k;
        }
    }
    return best;
}

// Hit tracker: a hit is a jump of the pulse since the last frame (it decays
// smoothly otherwise), so each hit counts once at any frame rate.
vec4 track(vec4 prev, float pulse, float dt, out bool hit) {
    hit = pulse > prev.r + 0.2;
    if (hit) {
        return vec4(pulse, 0.0, pulse, mod(prev.a + 1.0, 4096.0));
    }
    return vec4(pulse, min(prev.g + dt, 100.0), prev.b, prev.a);
}

// The mode one step from `cur` in direction `dir`, turning back at the ends.
float stepMode(float cur, float dir) {
    float t = cur + dir;
    if (t < 0.0 || t > float(CYM_MODES - 1)) {
        t = cur - dir;
    }
    return t;
}

void main() {
    int texel = int(gl_FragCoord.x);
    vec4 s0 = cymState(0);
    vec4 s1 = cymState(1);
    vec4 s2 = cymState(CYM_KICK);
    vec4 s3 = cymState(CYM_SNARE);
    vec4 s4 = cymState(CYM_HAT);
    vec4 s5 = cymState(CYM_NOTE);
    vec4 s6 = cymState(CYM_SECTION);
    vec4 s7 = cymState(7);
    float dt = min(uDelta, 0.1);
    if (uFrame < 0.5) {
        int start = int(floor(uSeed * 5.0)) + 2;
        s0 = vec4(float(start), float(start), 1.0, 0.0);
        s1 = vec4(float(start), 0.0, 0.0, 0.0);
        s2 = vec4(0.0, 100.0, 0.0, 0.0);
        s3 = s2;
        s4 = s2;
        s5 = vec4(0.0, 100.0, 0.0, 0.4);
        s6 = vec4(0.0);
        s7 = vec4(1.0 / 0.9, 0.0, 0.0, 0.0);
    }
    float alive = 1.0 - uSilence;
    float topMode = float(CYM_MODES - 1);

    bool kickHit, snareHit, hatHit, noteHit;
    vec4 kick = track(s2, uKick, dt, kickHit);
    vec4 snare = track(s3, uSnare, dt, snareHit);
    vec4 hat = track(s4, uHat, dt, hatHit);
    vec4 note = track(s5, uNote, dt, noteHit);
    note.a = noteHit ? uNotePitch : s5.a;

    // Sections. Drums: an envelope that each kick tops up. A riser is
    // lasting noise with no drums under it; it builds a step at a time and
    // the first kick after it (the drop) clears it.
    float drums = max(s6.r * exp(-dt / 1.0), kickHit ? 1.0 : 0.0);
    float riserPrev = s6.g;
    bool dropHit = kickHit && riserPrev > 0.3;
    float build = pow(clamp(uNoise / 0.9, 0.0, 1.0), 0.6) * (1.0 - smoothstep(0.15, 0.5, drums)) * alive;
    float riser = dropHit ? 0.0 : mix(riserPrev, build, 1.0 - exp(-dt / 0.12));
    float drop = dropHit ? 1.0 : s6.b * exp(-dt / (drums > 0.3 ? 40.0 : 4.0));
    float stepsPrev = s6.a;
    float steps = riser < 0.04 ? 0.0 : max(stepsPrev, floor(riser * 6.0));

    // Slow intensity: energy plus busy mids and treble (drops), seconds-scale.
    float want = clamp(0.5 * uEnergy + 0.8 * uMid + 0.3 * uTreble, 0.0, 1.0) * alive;
    float inten = mix(s1.a, want, 1.0 - exp(-dt / 1.0));

    float cur = s0.r;
    float prevMode = s0.g;
    float morph = s0.b;
    float held = s0.a + dt;
    float cand = s1.r;
    float candT = s1.g;
    float rate = s7.r;

    // The register: louder sections, a drop and a riser's steps all move
    // the figures towards higher, more intricate modes (and so does the
    // `complexity` setting, as it does for the loudest tone).
    float reg = 3.0 * inten + 2.5 * drop + steps + (p_complexity - 0.5) * 6.0;
    vec2 tone = dominantTone();
    int lo = int(inten * 9.0);
    int hi = min(5 + int(inten * 13.0), CYM_MODES - 1);
    float toneMode = clamp(float(clamp(nearestMode(tone.x), lo, hi)) + steps + floor(2.0 * drop + 0.5), 0.0, topMode);

    float next = cur;
    float nextRate = rate;
    if (dropHit) {
        // The drop throws the sand into a new, busier figure.
        next = max(toneMode, 6.0);
        if (abs(next - cur) < 0.5) {
            next = stepMode(cur, -2.0);
        }
        nextRate = 1.0 / 0.15;
    } else if (noteHit) {
        // Each key its own figure: low keys simple, high keys intricate. A
        // different key that lands on the same mode steps one mode its way.
        next = clamp(floor((uNotePitch - 0.34) * 40.0 + reg + 0.5), 0.0, topMode);
        float dp = uNotePitch - s5.a;
        if (abs(next - cur) < 0.5 && abs(dp) > 0.012) {
            next = stepMode(cur, dp > 0.0 ? 1.0 : -1.0);
        }
        nextRate = 1.0 / 0.1;
    } else if (steps > stepsPrev) {
        // Each step of a riser climbs one mode.
        next = stepMode(cur, 1.0);
        nextRate = 1.0 / 0.25;
    } else {
        bool audible = uEnergy > 0.04 && tone.y > 0.05;
        if (audible) {
            if (abs(toneMode - cand) < 0.5) {
                candT += dt;
            } else {
                cand = toneMode;
                candT = 0.0;
            }
        }
        // Notes hold the plate for a moment; then the tone may move it.
        if (abs(cand - cur) > 0.5 && candT > 0.3 && held > 1.4 && morph >= 1.0 && note.g > 0.8) {
            next = cand;
            nextRate = 1.0 / 0.9;
        }
    }
    if (abs(next - cur) > 0.5) {
        prevMode = morph > 0.5 ? cur : prevMode;
        cur = next;
        morph = 0.0;
        held = 0.0;
        rate = nextRate;
    }
    if (noteHit || dropHit) {
        cand = cur;
        candT = 0.0;
    }
    morph = min(morph + dt * rate, 1.0);

    // Drive: bass gives weight, overall energy the shaking, kicks a thump,
    // a riser a growing tremor.
    float kickEnv = kick.b * exp(-kick.g / 0.15);
    float target = (0.25 * uBass + 0.75 * uEnergy) * alive + 0.45 * kickEnv + 0.25 * riser;
    float drive = mix(s1.b, target * p_vibration, 1.0 - exp(-dt / 0.12));

    vec4 outv;
    if (texel == 0) {
        outv = vec4(cur, prevMode, morph, min(held, 1e4));
    } else if (texel == 1) {
        outv = vec4(cand, min(candT, 1e4), drive, inten);
    } else if (texel == CYM_KICK) {
        outv = kick;
    } else if (texel == CYM_SNARE) {
        outv = snare;
    } else if (texel == CYM_HAT) {
        outv = hat;
    } else if (texel == CYM_NOTE) {
        outv = note;
    } else if (texel == CYM_SECTION) {
        outv = vec4(drums, riser, drop, steps);
    } else {
        outv = vec4(rate, 0.0, 0.0, 0.0);
    }
    fragColor = outv;
}
