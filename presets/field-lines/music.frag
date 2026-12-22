// Field lines, music state (layout in field.glsl): turns each kick, snare,
// hi-hat and note pulse into one clean event at any frame rate, rings the
// pole for each note's pitch, follows a riser's build-up and the drop, and
// works out how each pole's cage moves this frame (puff and tumble).
// The trackers and the riser follow Ink's (adapted within Sonolux).
#include "field.glsl"

// A hit tracker: (seconds since the last hit, the pulse last frame,
// strength of the last hit, hits so far). A hit is a jump in the pulse of
// more than `jump` (it only decays otherwise); `gap` ignores a second jump
// sooner than that many seconds.
vec4 track(int i, float pulse, float jump, float gap) {
    vec4 prev = magMusic(i);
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

// The riser: (build-up 0..1, seconds since the drop, size of the drop, 0).
vec4 riser(vec4 kick) {
    vec4 st = magMusic(FL_RISER);
    float dt = clamp(uDelta, 0.0, 0.1);
    float alive = 1.0 - uSilence;
    // The analyzer's lasting-noise level or, earlier in a riser (before it
    // is loud enough to count as noise), treble with no bass under it, so
    // it grows over the whole riser. Drums hold it down.
    float hiss = uTreble * (1.0 - smoothstep(0.25, 0.5, uBass));
    float target = max(uNoise, 0.75 * hiss) * alive * mix(0.25, 1.0, smoothstep(0.3, 1.0, kick.r));
    // A kick that lands on a big build-up is a drop: it releases the
    // build-up at once and keeps it down for a moment, so the drop's first
    // kick blows the knot apart.
    float sinceDrop = min(st.g + dt, 100.0);
    float dropSize = st.b;
    if (kick.r == 0.0 && st.r > 0.25) {
        sinceDrop = 0.0;
        dropSize = clamp(st.r * 1.4, 0.0, 1.0);
    }
    target *= smoothstep(0.6, 1.5, sinceDrop);
    float tau = target > st.r ? 0.25 : (sinceDrop < 0.6 ? 0.04 : (kick.r < 0.3 ? 0.08 : 0.3));
    float build = mix(st.r, target, 1.0 - exp(-dt / tau));
    if (uFrame < 0.5) {
        return vec4(0.0, 100.0, 0.0, 0.0);
    }
    return vec4(build, sinceDrop, dropSize, 0.0);
}

// A pole's bell: rung when a note of its pitch starts.
vec4 bell(int k, vec4 note) {
    vec4 b = magMusic(FL_BELL + k);
    b.r = min(b.r + clamp(uDelta, 0.0, 0.1), 100.0);
    if (note.r == 0.0 && magNotePole(uNotePitch) == k) {
        b = vec4(0.0, 0.0, note.b, uNotePitch);
    }
    if (uFrame < 0.5) {
        b = vec4(100.0, 0.0, 0.0, 0.0);
    }
    return b;
}

// How far a snare's flip has turned a cage over, 0..1, `t` seconds after
// the snare: a fifth of it on the snare's own frame, nearly all of it
// within ~0.2 s.
float flipShape(float t) {
    return t < 0.0 ? 0.0 : 1.0 - exp(-(t + 0.02) / 0.08);
}

// How a pole's cage moves this frame: (puff scale, its ratio to last
// frame's, unused, tumble angle this frame). The puff is the kick's (out
// at once, back within ~0.2 s; the bass pole's the biggest) and a note's
// swell. The tumble is the snare's flip, which turns the upper poles'
// cages over (the lower ones a little), back and forth at alternate
// snares, plus a riser's slow tumble.
vec4 poleMotion(int k, vec4 kick, vec4 snare, vec4 b, float wind) {
    vec4 prev = magMusic(FL_POLE + k);
    float dt = clamp(uDelta, 0.0, 0.1);
    float kickShape = (1.0 - exp(-(kick.r + 0.02) / 0.025)) * exp(-kick.r / 0.08) * 1.7;
    float noteShape = (1.0 - exp(-(b.r + 0.02) / 0.04)) * exp(-b.r / 0.2) * 1.3;
    float g = p_burst * (1.0 - uSilence);
    float puff = 1.0 + g * (kick.b * (k == 0 ? 1.1 : 0.55) * kickShape + b.b * 0.25 * noteShape);
    float ratio = prev.r > 0.0 ? puff / prev.r : 1.0;
    float side = k % 2 == 0 ? 1.0 : -1.0;
    float sgn = (mod(snare.a, 2.0) < 0.5 ? 1.0 : -1.0) * side;
    float flip = snare.b * g * (k >= 2 ? 1.8 : 0.5);
    float tumble = sgn * flip * (flipShape(snare.r) - flipShape(snare.r - dt))
        + side * 0.8 * wind * (1.0 - uSilence) * dt;
    if (uFrame < 0.5) {
        return vec4(1.0, 1.0, 0.0, 0.0);
    }
    return vec4(puff, ratio, 0.0, tumble);
}

void main() {
    int i = int(gl_FragCoord.x);
    // Kicks closer than 80 ms are one hit (a bass note under the kick).
    vec4 kick = track(FL_KICK, uKick, 0.2, 0.08);
    vec4 snare = track(FL_SNARE, uSnare, 0.2, 0.0);
    // The note pulse never rises without a note, so a smaller jump counts:
    // under a riser's noise the pulse can already be high when a note
    // comes (as in Orbits).
    vec4 note = track(FL_NOTE, uNote, 0.1, 0.0);
    if (i == FL_KICK) {
        fragColor = kick;
    } else if (i == FL_SNARE) {
        fragColor = snare;
    } else if (i == FL_HAT) {
        fragColor = track(FL_HAT, uHat, 0.2, 0.0);
    } else if (i == FL_NOTE) {
        fragColor = note;
    } else if (i == FL_RISER) {
        fragColor = riser(kick);
    } else if (i >= FL_BELL && i < FL_BELL + MAG_POLES) {
        fragColor = bell(i - FL_BELL, note);
    } else if (i >= FL_POLE && i < FL_POLE + MAG_POLES) {
        int k = i - FL_POLE;
        fragColor = poleMotion(k, kick, snare, bell(k, note), magWind());
    } else if (i >= FL_TUMBLE && i < FL_TUMBLE + MAG_POLES) {
        // How far snares and a riser have tumbled this pole's axis, kept
        // with the same step the position pass turns its particles by.
        int k = i - FL_TUMBLE;
        float step = poleMotion(k, kick, snare, bell(k, note), magWind()).a;
        float a = uFrame < 0.5 ? 0.0 : mod(magMusic(i).r + step, TAU);
        fragColor = vec4(a, 0.0, 0.0, 0.0);
    } else {
        fragColor = vec4(0.0);
    }
}
