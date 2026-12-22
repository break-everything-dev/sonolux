// Ridge heights: texel (i, k) is line k's height at distance i / 127 from
// the plot's centre (0) to its edge (1), in r, how white-hot a fresh drum
// hit makes the line there, in g, and how brightly a fresh note lights it,
// in b. Line k shows the spectrum from k / (n - 1)
// of the history ago; the bass sits in the middle and the treble tapers
// into flat shoulders. Smoothed across bins so each line is a soft range of
// hills rather than a comb of spikes.
//
// The music is raised on the line that shows the moment it was heard, so
// every mark recedes with its own sound: a kick is a tall pulse in the
// middle (the pulsar's pulse), a snare a jagged burst across the flanks, a
// hi-hat a few small ticks on the shoulders, a note a sharp peak at its
// pitch (so a melody climbs the stack as a trail of peaks), and a riser a
// crackle of static that spreads back from the newest line as it builds.
// The drop (the first kick after a riser) erupts across its whole line.
#include "ridge.glsl"

// The spectrum occupies the central part of each line.
const float ACTIVE = 0.66;
// The very top of the analysed range is usually empty; stop a bit short.
const float SPAN = 0.88;

// How much of a hit heard `since` seconds ago is on line k: 1 on the line
// that shows that moment, shared with the next one as the hit moves back.
float onLine(float since, int k, float lineSec) {
    return max(1.0 - abs(float(k) - since / lineSec), 0.0);
}

// The same with a plateau: a pulse or a peak stays near full height while it
// crosses from one line to the next, instead of dipping to half on both.
float onLineHeld(float since, int k, float lineSec) {
    return clamp(1.25 - abs(float(k) - since / lineSec), 0.0, 1.0);
}

// A sharp peak of width w around distance c.
float peakAt(float d, float c, float w) {
    float x = (d - c) / w;
    return exp(-0.5 * x * x);
}

void main() {
    int i = int(gl_FragCoord.x);
    int k = int(gl_FragCoord.y);
    int n = lineCount();
    if (k >= n) {
        fragColor = vec4(0.0);
        return;
    }
    float age = float(k) / float(n - 1);
    float d = float(i) / float(PROFILE_TEXELS - 1);
    float f = d / ACTIVE;
    float h = 0.0;
    if (f < 1.06) {
        // Gaussian (sigma 8 bins), taps every 2 bins: the history texture's
        // linear filter averages the bins in between.
        float x = clamp(f, 0.0, 1.0) * SPAN;
        const float BIN = 1.0 / 512.0;
        float sum = 0.0;
        float norm = 0.0;
        for (int j = -9; j <= 9; j++) {
            float o = float(j) * 2.0;
            float w = exp(-0.5 * o * o / 64.0);
            sum += w * history(clamp(x + o * BIN, 0.0, 1.0), age);
            norm += w;
        }
        float v = sum / norm * (0.8 + 0.7 * f);
        // Peaks gather in the middle, like the pulsar plot: the centre is
        // emphasised and the treble tapers into the shoulders.
        float window = (1.0 - smoothstep(0.6, 1.0, f)) * mix(0.55, 1.0, exp(-f * f * 3.0));
        h = pow(clamp(v * 1.2, 0.0, 3.0), 1.7) * window;
    }
    // A whisper of texture on the flat shoulders, from the treble.
    float grain = history(0.55 + 0.35 * fract(d * 7.3 + float(k) * 0.37), age);
    h += 0.035 * grain * smoothstep(0.5, 0.9, f);

    float lineSec = HISTORY_SEC / float(n - 1);
    float ageSec = age * HISTORY_SEC;
    vec4 st = texelFetch(hits, ivec2(H_STATE, 0), 0);
    float build = st.x;
    float open = st.y;
    float hot = 0.0;
    float lit = 0.0;

    // The drop: the line where the first kick after a riser landed erupts
    // across its whole width, white-hot, the biggest burst of the song.
    float drop = st.w * onLineHeld(st.z, k, lineSec) * exp(-st.z / 1.0);
    if (drop > 0.0) {
        float jag = pow(1.0 - abs(noise(vec2(float(i) * 0.25, 91.7))), 4.0);
        float erupt = drop * (1.0 - smoothstep(0.85, 0.95, d)) * (0.3 + 0.7 * jag);
        h += 1.1 * erupt;
        hot = max(hot, erupt * exp(-st.z / 0.4));
    }

    // Kick: a needle-sharp pulse in the middle of its line that towers over
    // the range (added above the soft ceiling below), white-hot as it
    // lands, shrinking as it recedes. Taller after a riser (the drop).
    float kick = 0.0;
    for (int j = 0; j < N_KICKS; j++) {
        vec4 s = texelFetch(hits, ivec2(H_KICKS + j, 0), 0);
        float w = onLineHeld(s.x, k, lineSec);
        if (s.y > 0.0 && w > 0.0) {
            kick = max(kick, w * (0.6 + 0.4 * s.y) * exp(-s.x / 1.2));
            hot = max(hot, w * exp(-s.x / 0.2) * peakAt(d, 0.0, 0.05));
        }
    }
    float pulse = 1.25 * (1.0 + 0.4 * open + 0.35 * drop) * kick * peakAt(d, 0.0, 0.024 * (1.0 + 0.6 * drop));

    // Snare: a jagged burst across the flanks (where its noise sounds), a
    // different crackle for each snare, so a kick with a snare looks unlike
    // a kick alone.
    float flanks = smoothstep(0.28, 0.4, d) * (1.0 - smoothstep(0.8, 0.92, d));
    if (flanks > 0.0) {
        for (int j = 0; j < N_SNARES; j++) {
            vec4 s = texelFetch(hits, ivec2(H_SNARES + j, 0), 0);
            float w = onLine(s.x, k, lineSec);
            if (s.y > 0.0 && w > 0.0 && s.x < 2.0) {
                float jag = pow(1.0 - abs(noise(vec2(float(i) * 0.3, s.w * 7.31))), 5.0);
                float burst = w * (0.6 + 0.4 * s.y) * exp(-s.x / 0.45) * flanks * (0.2 + 0.8 * jag);
                h += 0.9 * (1.0 + 0.2 * open) * burst;
                hot = max(hot, burst * exp(-s.x / 0.25));
            }
        }
    }

    // Hi-hat: a few small ticks near the outer ends of the newest lines.
    for (int j = 0; j < N_HATS; j++) {
        vec4 s = texelFetch(hits, ivec2(H_HATS + j, 0), 0);
        float w = onLine(s.x, k, lineSec);
        if (s.y > 0.0 && w > 0.0 && s.x < 0.6) {
            float amp = w * (0.6 + 0.4 * s.y) * exp(-s.x / 0.15);
            for (int m = 0; m < 3; m++) {
                float tick = amp * peakAt(d, 0.79 + 0.13 * hash12(vec2(s.w, float(m))), 0.011);
                h += 0.45 * tick;
                hot = max(hot, tick);
            }
        }
    }

    // Notes: a sharp peak at the note's pitch on the line where the key was
    // struck (added above the soft ceiling, so it shows even on top of a
    // loud hill), lit in the palette's bright colour at first (the drums
    // burn white); it recedes with its line and fades, so a melody climbs
    // the stack as a trail of peaks. Taller during a riser, so the notes
    // show through its static, and after it, so the drop's melody stands
    // over its drums.
    float note = 0.0;
    for (int j = 0; j < N_NOTES; j++) {
        vec4 s = texelFetch(hits, ivec2(H_NOTES + j, 0), 0);
        float w = onLineHeld(s.x, k, lineSec);
        if (s.y > 0.0 && w > 0.0 && s.x < 3.0) {
            float pip = peakAt(d, s.z / SPAN * ACTIVE, 0.017);
            float amp = (0.5 + 0.5 * s.y) * (0.3 + 0.7 * exp(-s.x / 0.35)) * (1.0 - smoothstep(1.8, 3.0, s.x));
            note = max(note, w * amp * pip);
            lit = max(lit, w * pip * exp(-s.x / 0.3));
        }
    }
    pulse += (0.9 + 0.3 * build + 0.5 * open) * note;

    // Riser: static crackles along the upper spectrum and the shoulders of
    // the newest lines, rougher and reaching further back step by step as
    // it builds. It follows the build-up now, so the drop's first kick,
    // which clears the build-up, clears the static too.
    if (build > 0.01) {
        float reach = pow(build, 0.75) * exp(-ageSec / (0.15 + 1.3 * build));
        float where = smoothstep(0.2, 0.35, d) * (1.0 - smoothstep(0.92, 1.0, d));
        float phase = texelFetch(hits, ivec2(H_SLOW, 0), 0).z;
        float jag = pow(1.0 - abs(noise(vec2(float(i) * 0.35, phase + float(k) * 1.7))), 3.0);
        float hiss = reach * where * jag;
        h += 0.75 * hiss;
        hot = max(hot, 0.35 * hiss);
    }

    // Soft ceiling at 1 for the spectrum and the drums' marks; the kick's
    // pulse and the notes' peaks stand above it, softly capped at 2 so even
    // the drop's pulse stays on screen. They shrink as they recede, which
    // leaves room in the layout, and reach.frag measures the real tallest
    // point.
    h = 1.0 - exp(-1.3 * h) + pulse;
    if (h > 1.5) {
        h = 1.5 + 0.5 * (1.0 - exp(-(h - 1.5) / 0.5));
    }
    fragColor = vec4(h, clamp(hot, 0.0, 1.0), clamp(lit, 0.0, 1.0), 1.0);
}
