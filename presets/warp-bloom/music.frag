// Warp Bloom, music state (layout in music.glsl): turns each kick, snare,
// hi-hat and note pulse into one clean event at any frame rate, keeps the
// last four notes and their pitch, turns the light lines a notch on each
// snare, and follows a riser's build-up and the drop. The trackers and
// the riser are adapted from Ink (within Sonolux).
#include "warp.glsl"
#include "music.glsl"

// A hit tracker: a hit is a jump in the pulse of more than 0.2 (it only
// decays otherwise); `gap` ignores a second jump sooner than that many
// seconds.
vec4 track(int i, float pulse, float gap) {
    vec4 prev = musicAt(i);
    if (uFrame < 0.5) {
        return vec4(100.0, pulse, 0.0, 0.0);
    }
    float since = prev.r + clamp(uDelta, 0.0, 0.1);
    float strength = prev.b;
    float count = prev.a;
    if (pulse > prev.g + 0.2 && since > gap) {
        since = 0.0;
        strength = clamp(pulse, 0.0, 1.0);
        count = mod(count + 1.0, 4096.0);
    }
    return vec4(min(since, 100.0), pulse, strength, count);
}

// The riser: (build-up 0..1, seconds since the drop, size of the drop,
// seconds it has been building).
vec4 riser(vec4 kick) {
    vec4 st = musicAt(T_RISER);
    float dt = clamp(uDelta, 0.0, 0.1);
    float alive = 1.0 - uSilence;
    // The analyzer's lasting-noise level or, earlier in a riser (before it
    // is loud enough to count as noise), treble with no bass under it, so
    // it grows over the whole riser. Drums hold it down.
    float hiss = uTreble * (1.0 - smoothstep(0.25, 0.5, uBass));
    float target = max(uNoise, 0.75 * hiss) * alive * mix(0.25, 1.0, smoothstep(0.3, 1.0, kick.r));
    // A kick that lands on a big build-up is a drop: it releases the
    // build-up at once and keeps it down for a moment, so the drop lands
    // on a clear picture.
    float sinceDrop = min(st.g + dt, 100.0);
    float dropSize = st.b;
    if (kick.r == 0.0 && st.r > 0.25) {
        sinceDrop = 0.0;
        dropSize = clamp(st.r * 1.4, 0.0, 1.0);
    }
    target *= smoothstep(0.6, 1.5, sinceDrop);
    float tau = target > st.r ? 0.25 : (sinceDrop < 0.6 ? 0.04 : (kick.r < 0.3 ? 0.08 : 0.3));
    float build = mix(st.r, target, 1.0 - exp(-dt / tau));
    float age = build > 0.12 && sinceDrop > 0.0 ? min(st.a + dt, 100.0) : 0.0;
    if (uFrame < 0.5) {
        return vec4(0.0, 100.0, 0.0, 0.0);
    }
    return vec4(build, sinceDrop, dropSize, age);
}

// The lines' angle (now, aimed at, tilt now, tilt aimed at): a slow turn
// with the music, and a notch further on each snare, eased in about a
// tenth of a second. Each note tilts them by its pitch (higher notes
// anticlockwise, lower ones clockwise), so they follow a melody like a
// needle and settle back between phrases. The turn wraps (both values
// together) so the angle never loses precision.
vec4 lines(vec4 snare, vec4 note) {
    vec4 st = musicAt(T_LINES);
    if (uFrame < 0.5) {
        return vec4(uSeed * TAU, uSeed * TAU, 0.0, 0.0);
    }
    float dt = clamp(uDelta, 0.0, 0.1);
    float aim = st.g + dt * 0.07 * uMusicRate;
    if (hitNow(snare)) {
        aim += snareDir(snare) * (0.3 + 0.2 * snare.b);
    }
    float now = mix(st.r, aim, 1.0 - exp(-dt / 0.09));
    float wrap = TAU * floor(now / TAU);
    float tiltAim = st.a * exp(-dt / 0.6);
    if (hitNow(note)) {
        tiltAim = 0.2 * clamp((uNotePitch - 0.45) / 0.07, -1.0, 1.0) * (0.6 + 0.4 * note.b);
    }
    float tilt = mix(st.b, tiltAim, 1.0 - exp(-dt / 0.05));
    return vec4(now - wrap, aim - wrap, tilt, tiltAim);
}

// One of the last four notes: a new note takes the slot after the last
// one's, with its pitch and strength.
vec4 noteSlot(int slot, vec4 note) {
    vec4 prev = musicAt(T_NOTES + slot);
    if (uFrame < 0.5) {
        return vec4(0.5, 100.0, 0.0, 0.0);
    }
    if (hitNow(note) && int(mod(note.a, float(NOTE_SLOTS))) == slot) {
        return vec4(uNotePitch, 0.0, note.b, 0.0);
    }
    return vec4(prev.r, min(prev.g + clamp(uDelta, 0.0, 0.1), 100.0), prev.b, 0.0);
}

void main() {
    int i = int(gl_FragCoord.x);
    // Kicks closer than 80 ms are one hit (a bass note under the kick).
    vec4 kick = track(T_KICK, uKick, 0.08);
    if (i == T_KICK) {
        fragColor = kick;
    } else if (i == T_SNARE) {
        fragColor = track(T_SNARE, uSnare, 0.0);
    } else if (i == T_HAT) {
        fragColor = track(T_HAT, uHat, 0.0);
    } else if (i == T_NOTE) {
        fragColor = track(T_NOTE, uNote, 0.0);
    } else if (i == T_RISER) {
        fragColor = riser(kick);
    } else if (i == T_LINES) {
        fragColor = lines(track(T_SNARE, uSnare, 0.0), track(T_NOTE, uNote, 0.0));
    } else if (i >= T_NOTES && i < T_NOTES + NOTE_SLOTS) {
        fragColor = noteSlot(i - T_NOTES, track(T_NOTE, uNote, 0.0));
    } else {
        fragColor = vec4(0.0);
    }
}
