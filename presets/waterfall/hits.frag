// Waterfall hit tracker (layout in waterfall.glsl).
//
// The trackers turn each kick, snare, hi-hat and note pulse into one clean
// event at any frame rate, and the slots remember the last few of each
// kind with their age, so rows.frag can mark them on the history row where
// they were heard. The state texels follow a riser's build-up, remember
// the drop that cleared it and how open the picture stays after it, and
// the kick's surge.
#include "waterfall.glsl"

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

// One slot of a recent-hits ring: ages every frame, and takes the new hit
// when it is this slot's turn.
vec4 slot(int i, int first, int n, vec4 tracker, float pitch) {
    vec4 s = texelFetch(hits, ivec2(i, 0), 0);
    s.x = min(s.x + clamp(uDelta, 0.0, 0.1), 100.0);
    if (tracker.r == 0.0 && i - first == int(mod(tracker.a, float(n)))) {
        s = vec4(0.0, tracker.b, pitch, 0.0);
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
    // A note's pulse can still be high when the next one comes (a fast
    // run), so a smaller jump counts.
    vec4 note = track(H_NOTE, uNote, 0.08);

    vec4 st = texelFetch(hits, ivec2(H_STATE, 0), 0);
    vec4 slow = texelFetch(hits, ivec2(H_SLOW, 0), 0);
    float bass = mix(slow.x, uBass * alive, 1.0 - exp(-dt / 0.25));
    // The kick's surge: each kick adds an impulse that fades over ~0.3 s;
    // the surge follows it within a frame or two, so the waterfall lurches
    // forward on the kick and settles, never jumping.
    float impulse = slow.y * exp(-dt / 0.3);
    if (kick.r == 0.0) {
        impulse = min(impulse + 0.5 + 0.5 * kick.b, 1.5);
    }
    float surge = mix(slow.z, impulse, 1.0 - exp(-dt / 0.035));
    // A riser's build-up, 0..1: the analyzer's lasting-noise level or,
    // earlier in a riser (before it is loud enough to count as noise),
    // treble with no bass under it, so it grows over the whole riser.
    // Drums hold it down, and while a kick lands it falls at once: the
    // drop's first beat clears it. (Adapted from Wormhole.)
    float hiss = uTreble * (1.0 - smoothstep(0.25, 0.5, bass));
    float target = max(uNoise, 0.75 * hiss) * alive * mix(0.25, 1.0, smoothstep(0.3, 1.0, kick.r));
    float tau = target > st.x ? 0.25 : (kick.r < 0.3 ? 0.08 : 0.3);
    float build = mix(st.x, target, 1.0 - exp(-dt / tau));
    // The phase of a riser's shimmer: it moves faster as the riser builds.
    float shimmer = mod(slow.w + dt * (0.3 + 4.0 * build), 512.0);
    // After a riser the picture stays open for a while, so a drop looks
    // different from a groove that had no build-up.
    float open = max(st.y * exp(-dt / 20.0), build);
    // A kick that lands on a big build-up is a drop: remember when, so the
    // history from before it cools and the drop lands on a clear plane.
    float sinceClear = min(st.z + dt, 100.0);
    float cleared = st.w;
    if (kick.r == 0.0 && st.x > 0.3) {
        sinceClear = 0.0;
        cleared = clamp(st.x * 1.4, 0.0, 1.0);
    }
    if (uFrame < 0.5) {
        build = 0.0;
        open = 0.0;
        sinceClear = 100.0;
        cleared = 0.0;
        bass = 0.0;
        impulse = 0.0;
        surge = 0.0;
        shimmer = 0.0;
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
        fragColor = vec4(build, open, sinceClear, cleared);
    } else if (i == H_SLOW) {
        fragColor = vec4(bass, impulse, surge, shimmer);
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
