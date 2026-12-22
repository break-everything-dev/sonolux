// Phosphor's music state (layout in phosphor.glsl), one texel each:
// trackers that turn each kick, snare, hi-hat and note pulse into one
// clean event at any frame rate; a riser's build-up and the drop that
// releases it; and where the latest note puts the beam.
// The trackers and the riser are adapted from Orbits (within Sonolux).
#include "phosphor.glsl"

// A hit tracker: (seconds since the last hit, the pulse last frame,
// strength of the last hit, hits so far). A hit is a jump in the pulse
// of more than `jump`, which otherwise only decays; `gap` ignores a second
// jump sooner than that many seconds.
vec4 tracker(int i, float pulse, float jump, float gap) {
    vec4 prev = evGet(i);
    if (uFrame < 0.5) {
        return vec4(100.0, pulse, 0.0, 0.0);
    }
    float since = prev.r + clamp(uDelta, 0.0, 0.1);
    float strength = prev.b;
    float count = prev.a;
    if (pulse > prev.g + jump && since > gap) {
        since = 0.0;
        strength = pulse;
        count = mod(count + 1.0, 4096.0);
    }
    return vec4(min(since, 100.0), pulse, strength, count);
}

// The riser: (build-up 0..1, seconds since the drop, size of the drop,
// spin). As it builds, the trace spins faster and faster; once it is
// released, the spin settles back to upright within ~0.3 s.
vec4 riser(vec4 kick) {
    vec4 st = evGet(EV_RISER);
    float dt = clamp(uDelta, 0.0, 0.1);
    float alive = 1.0 - uSilence;
    // The analyzer's lasting-noise level or, earlier in a riser (before it
    // is loud enough to count as noise), treble with no bass under it, so
    // it grows over the whole riser. Drums hold it down.
    float hiss = uTreble * (1.0 - smoothstep(0.25, 0.5, uBass));
    float target = max(uNoise, 0.75 * hiss) * alive * mix(0.25, 1.0, smoothstep(0.3, 1.0, kick.r));
    // A kick that lands on a big build-up is a drop: it releases the
    // build-up within ~0.15 s and keeps it down for a moment, so the drop
    // lands on a clean screen.
    float sinceDrop = min(st.g + dt, 100.0);
    float dropSize = st.b;
    if (kick.r == 0.0 && st.r > 0.25) {
        sinceDrop = 0.0;
        dropSize = clamp(st.r * 1.4, 0.0, 1.0);
    }
    target *= smoothstep(0.6, 1.5, sinceDrop);
    float tau = target > st.r ? 0.25 : (sinceDrop < 0.6 ? 0.05 : (kick.r < 0.3 ? 0.08 : 0.3));
    float build = mix(st.r, target, 1.0 - exp(-dt / tau));
    float wind = windOf(build);
    float spin = st.a;
    if (wind > 0.02) {
        spin = mod(spin + dt * TAU * 0.9 * pow(wind, 1.5), TAU);
    } else {
        spin = mix(spin, TAU * floor(spin / TAU + 0.5), 1.0 - exp(-dt / 0.1));
    }
    if (uFrame < 0.5) {
        return vec4(0.0, 100.0, 0.0, 0.0);
    }
    return vec4(build, sinceDrop, dropSize, spin);
}

// The keyboard: (the beam's offset along the keyboard axis -1..1, eased;
// the latest note's place on that axis; seconds since that note; its
// strength). Each note moves the trace to its pitch's place within
// ~0.1 s; after a pause it drifts back to the middle. Notes below the
// keyboard (a bass line) are left out.
vec4 keyboard(vec4 note) {
    vec4 st = evGet(EV_PITCH);
    float dt = clamp(uDelta, 0.0, 0.1);
    float key = st.g;
    float since = min(st.b + dt, 100.0);
    float strength = st.a;
    if (note.r == 0.0 && uNotePitch > KEYBOARD_LOW) {
        key = noteAxis(uNotePitch);
        since = 0.0;
        strength = note.b;
    }
    bool playing = since < 1.5;
    float target = playing ? key : 0.0;
    float place = mix(st.r, target, 1.0 - exp(-dt / (playing ? 0.05 : 0.8)));
    if (uFrame < 0.5) {
        return vec4(0.0, 0.0, 100.0, 0.0);
    }
    return vec4(place, key, since, strength);
}

void main() {
    int k = int(gl_FragCoord.x);
    // Kicks closer than 80 ms are one hit (a bass note under the kick).
    vec4 kick = tracker(EV_KICK, uKick, 0.2, 0.08);
    vec4 snare = tracker(EV_SNARE, uSnare, 0.2, 0.0);
    vec4 hat = tracker(EV_HAT, uHat, 0.2, 0.0);
    // In a fast run the note pulse is still high when the next note comes,
    // and between two frames its jump can look smaller than it was (it
    // decays in between), so a smaller jump counts; the pulse never rises
    // without a note.
    vec4 note = tracker(EV_NOTE, uNote, 0.08, 0.0);

    if (k == EV_KICK) {
        fragColor = kick;
    } else if (k == EV_SNARE) {
        fragColor = snare;
    } else if (k == EV_HAT) {
        fragColor = hat;
    } else if (k == EV_NOTE) {
        fragColor = note;
    } else if (k == EV_RISER) {
        fragColor = riser(kick);
    } else if (k == EV_PITCH) {
        fragColor = keyboard(note);
    } else {
        fragColor = vec4(0.0);
    }
}
