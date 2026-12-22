// Edge String, music state (layout in string.glsl): turns each kick,
// snare, hi-hat and note pulse into one clean event at any frame rate, and
// follows a riser's build-up, the drop and the phase of the hum a riser
// gives the string. The trackers and the riser follow Ink's (adapted
// within Sonolux).
#include "string.glsl"

// A hit tracker: a hit is a jump in the pulse of more than `jump` (it only
// decays otherwise); `gap` ignores a second jump sooner than that many
// seconds.
vec4 track(int i, float pulse, float jump, float gap) {
    vec4 prev = musicAt(i);
    if (uFrame < 0.5) {
        return vec4(100.0, pulse, 0.0, 0.0);
    }
    float since = prev.r + clamp(uDelta, 0.0, 0.1);
    float strength = prev.b;
    float count = prev.a;
    if (pulse > prev.g + jump && since > gap) {
        since = 0.0;
        strength = clamp(pulse, 0.0, 1.0);
        count = mod(count + 1.0, 4096.0);
    }
    return vec4(min(since, 100.0), pulse, strength, count);
}

// The riser: (build-up 0..1, seconds since the drop, size of the drop,
// phase of the hum).
vec4 riser(vec4 kick) {
    vec4 st = musicAt(S_RISER);
    float dt = clamp(uDelta, 0.0, 0.1);
    float alive = 1.0 - uSilence;
    // The analyzer's lasting-noise level or, earlier in a riser (before it
    // is loud enough to count as noise), treble with no bass under it, so
    // it grows over the whole riser. Drums hold it down.
    float hiss = uTreble * (1.0 - smoothstep(0.25, 0.5, uBass));
    float target = max(uNoise, 0.75 * hiss) * alive * mix(0.25, 1.0, smoothstep(0.3, 1.0, kick.r));
    // A kick that lands on a big build-up is a drop: it releases the
    // build-up at once and keeps it down for a moment, so the drop's first
    // kick lands on a calm string.
    float sinceDrop = min(st.g + dt, 100.0);
    float dropSize = st.b;
    if (kick.r == 0.0 && st.r > 0.25) {
        sinceDrop = 0.0;
        dropSize = clamp(st.r * 1.4, 0.0, 1.0);
    }
    target *= smoothstep(0.6, 1.5, sinceDrop);
    float tau = target > st.r ? 0.25 : (sinceDrop < 0.6 ? 0.04 : (kick.r < 0.3 ? 0.08 : 0.3));
    float build = mix(st.r, target, 1.0 - exp(-dt / tau));
    // The hum's ripple runs faster as the string tightens (1 to 2.5 waves
    // pass a point each second).
    float phase = mod(st.a + TAU * (1.0 + 1.5 * riserTension(st)) * dt, TAU);
    if (uFrame < 0.5) {
        return vec4(0.0, 100.0, 0.0, 0.0);
    }
    return vec4(build, sinceDrop, dropSize, phase);
}

void main() {
    int i = int(gl_FragCoord.x);
    // Kicks closer than 80 ms are one hit (a bass note under the kick).
    vec4 kick = track(S_KICK, uKick, 0.2, 0.08);
    if (i == S_KICK) {
        fragColor = kick;
    } else if (i == S_SNARE) {
        fragColor = track(S_SNARE, uSnare, 0.2, 0.0);
    } else if (i == S_HAT) {
        fragColor = track(S_HAT, uHat, 0.2, 0.0);
    } else if (i == S_NOTE) {
        // The note pulse never rises without a note, so a smaller jump
        // counts: under a riser's noise the pulse can already be high when
        // a note comes (as in Field Lines).
        fragColor = track(S_NOTE, uNote, 0.1, 0.0);
    } else if (i == S_RISER) {
        fragColor = riser(kick);
    } else {
        fragColor = vec4(0.0);
    }
}
