// Cymatics plate state: find the dominant tone, pick the matching resonant
// mode, and switch modes only when the new one has been dominant for a
// moment (so the figure does not flicker between notes).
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

void main() {
    vec4 s0 = texelFetch(plate, ivec2(0, 0), 0);
    vec4 s1 = texelFetch(plate, ivec2(1, 0), 0);
    float dt = min(uDelta, 0.1);
    if (uFrame < 0.5) {
        int start = int(floor(uSeed * 5.0)) + 2;
        s0 = vec4(float(start), float(start), 1.0, 0.0);
        s1 = vec4(float(start), 0.0, 0.0, 0.0);
    }
    float cur = s0.r;
    float prevMode = s0.g;
    float morph = s0.b;
    float held = s0.a + dt;
    float cand = s1.r;
    float candT = s1.g;

    // Slow intensity: energy plus busy mids and treble (drops), seconds-scale.
    float alive = 1.0 - uSilence;
    float want = clamp(0.5 * uEnergy + 0.8 * uMid + 0.3 * uTreble, 0.0, 1.0) * alive;
    float inten = mix(s1.a, want, 1.0 - exp(-dt / 1.0));

    vec2 tone = dominantTone();
    bool audible = uEnergy > 0.04 && tone.y > 0.05;
    if (audible) {
        // The tone picks the mode, within a range set by the intensity:
        // quiet passages keep to low, simple modes, drops to high, busy ones.
        int lo = int(inten * 9.0);
        int hi = min(5 + int(inten * 13.0), CYM_MODES - 1);
        float target = float(clamp(nearestMode(tone.x), lo, hi));
        if (abs(target - cand) < 0.5) {
            candT += dt;
        } else {
            cand = target;
            candT = 0.0;
        }
    }
    if (abs(cand - cur) > 0.5 && candT > 0.3 && held > 1.4 && morph >= 1.0) {
        prevMode = cur;
        cur = cand;
        morph = 0.0;
        held = 0.0;
    }
    morph = min(morph + dt / 0.9, 1.0);

    // Drive: bass gives weight, overall energy the shaking, beats a thump.
    float target = (0.25 * uBass + 0.75 * uEnergy) * (1.0 - uSilence) + 0.5 * beatSwell();
    float drive = mix(s1.b, target * p_vibration, 1.0 - exp(-dt / 0.12));

    if (gl_FragCoord.x < 1.0) {
        fragColor = vec4(cur, prevMode, morph, min(held, 1e4));
    } else {
        fragColor = vec4(cand, min(candT, 1e4), drive, inten);
    }
}
