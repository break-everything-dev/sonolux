// Ridgeline hit tracker (layout in ridge.glsl), adapted from Waterfall's.
//
// The trackers turn each kick, snare, hi-hat and note pulse into one clean
// event at any frame rate, and the slots remember the last few of each
// kind with their age, so profile.frag can raise them on the line that
// shows the moment they were heard. The state texels follow a riser's
// build-up, how open the picture stays after it, and the kick's surge.
#include "ridge.glsl"

// A hit tracker: (seconds since the last hit, the pulse last frame,
// strength of the last hit, hits so far). A hit is a jump in the pulse,
// which otherwise only decays.
vec4 track(int i, float pulse, float jump) {
    vec4 prev = texelFetch(hits, ivec2(i, 0), 0);
    if (uFrame < 0.5) {
        return vec4(100.0, pulse, 0.0, 0.0);
    }
    float since = prev.r + clamp(uDelta, 0.0, 0.1);
    float strength = prev.b;
    float count = prev.a;
    if (pulse > prev.g + jump) {
        since = 0.0;
        strength = pulse;
        count = mod(count + 1.0, 4096.0);
    }
    return vec4(min(since, 100.0), pulse, strength, count);
}

// The note tracker, like track(). The analyzer's note pulse only rises when
// a note is louder than what is left of the last one, so in a fast run a
// softer note does not jump it; but the pitch of the latest note changes
// with every note it finds, so a change of pitch is a new note too.
vec4 trackNote(float pitchBefore) {
    vec4 prev = texelFetch(hits, ivec2(H_NOTE, 0), 0);
    if (uFrame < 0.5) {
        return vec4(100.0, uNote, 0.0, 0.0);
    }
    float since = prev.r + clamp(uDelta, 0.0, 0.1);
    float strength = prev.b;
    float count = prev.a;
    bool jumped = uNote > prev.g + 0.08;
    bool moved = abs(uNotePitch - pitchBefore) > 1e-4 && uNote > 0.05;
    if (jumped || moved) {
        since = 0.0;
        strength = max(uNote, 0.5);
        count = mod(count + 1.0, 4096.0);
    }
    return vec4(min(since, 100.0), uNote, strength, count);
}

// One slot of a recent-hits ring: ages every frame, and takes the new hit
// when it is this slot's turn.
vec4 slot(int i, int first, int n, vec4 tracker, float pitch) {
    vec4 s = texelFetch(hits, ivec2(i, 0), 0);
    s.x = min(s.x + clamp(uDelta, 0.0, 0.1), 100.0);
    if (tracker.r == 0.0 && i - first == int(mod(tracker.a, float(n)))) {
        s = vec4(0.0, tracker.b, pitch, tracker.a);
    }
    if (uFrame < 0.5) {
        s = vec4(100.0, 0.0, 0.0, 0.0);
    }
    return s;
}

void main() {
    int i = int(gl_FragCoord.x);
    float dt = clamp(uDelta, 0.0, 0.1);
    float alive = 1.0 - uSilence;
    vec4 kick = track(H_KICK, uKick, 0.2);
    vec4 snare = track(H_SNARE, uSnare, 0.2);
    vec4 hat = track(H_HAT, uHat, 0.2);
    vec4 st = texelFetch(hits, ivec2(H_STATE, 0), 0);
    vec4 slow = texelFetch(hits, ivec2(H_SLOW, 0), 0);
    // A note's pulse can still be high when the next one comes (a fast
    // run), so a smaller jump counts, and so does a change of pitch.
    vec4 note = trackNote(slow.w);
    // The kick's surge: each kick adds an impulse that fades over ~0.3 s;
    // the surge follows it within a frame or two, so the ridges heave on
    // the kick and settle, never jumping.
    float impulse = slow.x * exp(-dt / 0.3);
    if (kick.r == 0.0) {
        impulse = min(impulse + 0.5 + 0.5 * kick.b, 1.5);
    }
    float surge = mix(slow.y, impulse, 1.0 - exp(-dt / 0.035));
    // A riser's build-up, 0..1: the analyzer's lasting-noise level or,
    // earlier in a riser (before it is loud enough to count as noise),
    // treble with no bass under it, so it grows over the whole riser.
    // Drums hold it down, and while a kick lands it falls at once: the
    // drop's first beat clears it. (As in Waterfall and Wormhole.)
    float hiss = uTreble * (1.0 - smoothstep(0.25, 0.5, uBass));
    float target = max(uNoise, 0.75 * hiss) * alive * mix(0.25, 1.0, smoothstep(0.3, 1.0, kick.r));
    // A kick that lands on a big build-up is a drop: it clears the build-up
    // within ~0.15 s and keeps it down for a moment, so the drop lands on
    // clean lines.
    float sinceDrop = min(st.z + dt, 100.0);
    float dropSize = st.w;
    if (kick.r == 0.0 && st.x > 0.25) {
        sinceDrop = 0.0;
        dropSize = clamp(st.x * 1.4, 0.0, 1.0);
    }
    target *= smoothstep(0.6, 1.5, sinceDrop);
    float tau = target > st.x ? 0.25 : (sinceDrop < 0.6 ? 0.05 : (kick.r < 0.3 ? 0.08 : 0.3));
    float build = mix(st.x, target, 1.0 - exp(-dt / tau));
    // After a riser the picture stays open for a while, so a drop looks
    // different from a groove that had no build-up.
    float open = max(st.y * exp(-dt / 20.0), build);
    // The riser's static crackles faster as it builds.
    float phase = mod(slow.z + dt * (2.0 + 10.0 * build), 512.0);
    if (uFrame < 0.5) {
        build = 0.0;
        open = 0.0;
        sinceDrop = 100.0;
        dropSize = 0.0;
        impulse = 0.0;
        surge = 0.0;
        phase = 0.0;
    }

    if (i == H_KICK) {
        fragColor = kick;
    } else if (i == H_SNARE) {
        fragColor = snare;
    } else if (i == H_HAT) {
        fragColor = hat;
    } else if (i == H_NOTE) {
        fragColor = note;
    } else if (i == H_STATE) {
        fragColor = vec4(build, open, sinceDrop, dropSize);
    } else if (i == H_SLOW) {
        fragColor = vec4(impulse, surge, phase, uNotePitch);
    } else if (i < H_SNARES) {
        fragColor = slot(i, H_KICKS, N_KICKS, kick, 0.0);
    } else if (i < H_HATS) {
        fragColor = slot(i, H_SNARES, N_SNARES, snare, 0.0);
    } else if (i < H_NOTES) {
        fragColor = slot(i, H_HATS, N_HATS, hat, 0.0);
    } else {
        fragColor = slot(i, H_NOTES, N_NOTES, note, uNotePitch);
    }
}
