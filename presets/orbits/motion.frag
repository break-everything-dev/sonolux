// Orbits state (layout in orbits.glsl).
//
// Row 0 integrates each planet's angle by music time: angular speed follows
// a Kepler-like falloff with radius, sped up by the planet's band, by a
// riser's build-up, and by a short surge on each snare.
// Row 1 rings a planet's bell when a note of its pitch starts, and lights
// a glint on an inner planet at each hi-hat.
// Row 2 turns each kick, snare, hi-hat and note pulse into one clean event
// at any frame rate, and follows a riser's build-up and the drop.
// The trackers and the riser follow Ridgeline's (adapted within Sonolux).
#include "orbits.glsl"

// A hit tracker: (seconds since the last hit, the pulse last frame,
// strength of the last hit, hits so far). A hit is a jump in the pulse
// of more than `jump`, which otherwise only decays; `gap` ignores a second
// jump sooner than that many seconds.
vec4 track(int i, float pulse, float jump, float gap) {
    vec4 prev = orbTrack(i);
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

// The riser: (build-up 0..1, seconds since the drop, size of the drop, 0).
vec4 riser(vec4 kick) {
    vec4 st = orbTrack(T_RISER);
    float dt = clamp(uDelta, 0.0, 0.1);
    float alive = 1.0 - uSilence;
    // The analyzer's lasting-noise level or, earlier in a riser (before it
    // is loud enough to count as noise), treble with no bass under it, so
    // it grows over the whole riser. Drums hold it down.
    float hiss = uTreble * (1.0 - smoothstep(0.25, 0.5, uBass));
    float target = max(uNoise, 0.75 * hiss) * alive * mix(0.25, 1.0, smoothstep(0.3, 1.0, kick.r));
    // A kick that lands on a big build-up is a drop: it releases the
    // build-up within ~0.15 s and keeps it down for a moment, so the drop
    // lands on a clean orrery.
    float sinceDrop = min(st.g + clamp(uDelta, 0.0, 0.1), 100.0);
    float dropSize = st.b;
    if (kick.r == 0.0 && st.r > 0.25) {
        sinceDrop = 0.0;
        dropSize = clamp(st.r * 1.4, 0.0, 1.0);
    }
    target *= smoothstep(0.6, 1.5, sinceDrop);
    float tau = target > st.r ? 0.25 : (sinceDrop < 0.6 ? 0.05 : (kick.r < 0.3 ? 0.08 : 0.3));
    float build = mix(st.r, target, 1.0 - exp(-dt / tau));
    if (uFrame < 0.5) {
        return vec4(0.0, 100.0, 0.0, 0.0);
    }
    return vec4(build, sinceDrop, dropSize, 0.0);
}

void main() {
    int k = int(gl_FragCoord.x);
    int row = int(gl_FragCoord.y);
    float dt = clamp(uDelta, 0.0, 0.1);
    // Kicks closer than 80 ms are one hit (a bass note under the kick).
    vec4 kick = track(T_KICK, uKick, 0.2, 0.08);
    vec4 snare = track(T_SNARE, uSnare, 0.2, 0.0);
    vec4 hat = track(T_HAT, uHat, 0.2, 0.0);
    // In a fast run the note pulse is still high when the next note comes,
    // and between two frames its jump can look smaller than it was (it
    // decays in between), so a smaller jump counts; the pulse never rises
    // without a note.
    vec4 note = track(T_NOTE, uNote, 0.08, 0.0);
    vec4 rs = riser(kick);

    if (row == ROW_TRACK) {
        if (k == T_KICK) {
            fragColor = kick;
        } else if (k == T_SNARE) {
            fragColor = snare;
        } else if (k == T_HAT) {
            fragColor = hat;
        } else if (k == T_NOTE) {
            fragColor = note;
        } else if (k == T_RISER) {
            fragColor = rs;
        } else {
            fragColor = vec4(0.0);
        }
        return;
    }

    if (row == ROW_BELL) {
        vec4 b = orbBell(k);
        b.r = min(b.r + dt, 100.0);
        b.b = min(b.b + dt, 100.0);
        if (note.r == 0.0 && orbNotePlanet(uNotePitch) == k) {
            b.r = 0.0;
            b.g = note.b;
        }
        if (hat.r == 0.0 && int(mod(hat.a, float(HAT_PLANETS))) == k) {
            b.b = 0.0;
            b.a = hat.b;
        }
        if (uFrame < 0.5) {
            b = vec4(100.0, 0.0, 100.0, 0.0);
        }
        fragColor = b;
        return;
    }

    vec4 st = orbState(k);
    if (uFrame < 0.5) {
        st = vec4(hash11(float(k) + uSeed * 13.0) * TAU, uMusicTime, 0.0, 0.0);
    }
    float dm = clamp(uMusicTime - st.g, 0.0, 0.2);
    float level = mix(st.b, orbLevel(k), 1.0 - exp(-dt / 0.15));
    float r = orbRadius(k);
    float wind = orbWind(rs);
    float omega = 0.11 * pow(r, -1.5) * (0.35 + 1.4 * level) * (1.0 + 1.2 * wind);
    // A riser winds the orrery up: every planet races faster as it builds
    // (real seconds, as music time crawls under a riser).
    float spin = 1.4 * wind / max(r, 0.3);
    // The snare's surge (real seconds too, so it lands at once): about the
    // same speed along the orbit for every planet, so the inner ones swing
    // round further.
    float surge = 1.5 * orbEnv(snare, 0.2) / max(r, 0.35);
    float ang = mod(st.r + omega * p_speed * dm + (spin * p_speed + surge) * dt, TAU);
    // Trail length follows the speed, the riser's spin included.
    fragColor = vec4(ang, uMusicTime, level, omega + 0.35 * spin);
}
