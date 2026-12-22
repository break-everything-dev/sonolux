// Hyperspace flight state, one texel per slot (layout in hyperspace.glsl).
//
// Texel 0 integrates the flight: a cruising speed that follows the
// smoothed loudness, plus a lurch forward at each kick and a wind-up while
// a riser builds. Texels 2-5 track the kick, snare, hi-hat and note pulses,
// so each hit is one clean event at any frame rate. The beacon texels
// remember where along the flight the last few notes lit a beacon, and
// their pitch.
#include "hyperspace.glsl"

// A hit tracker: (seconds since the last hit, the pulse last frame,
// strength of the last hit, hits so far). A hit is a jump in the pulse,
// which otherwise only decays.
vec4 track(int i, float pulse) {
    vec4 prev = hsState(i);
    if (uFrame < 0.5) {
        return vec4(100.0, pulse, 0.0, 0.0);
    }
    float since = prev.r + clamp(uDelta, 0.0, 0.1);
    float strength = prev.b;
    float count = prev.a;
    if (pulse > prev.g + 0.2) {
        since = 0.0;
        strength = pulse;
        count = mod(count + 1.0, 4096.0);
    }
    return vec4(min(since, 100.0), pulse, strength, count);
}

void main() {
    int i = int(gl_FragCoord.x);
    float dt = clamp(uDelta, 0.0, 0.1);
    float alive = 1.0 - uSilence;
    vec4 f0 = hsState(S_FLIGHT);
    vec4 mo = hsState(S_MOTION);
    vec4 lv = hsState(S_LEVELS);
    vec4 kick = track(S_KICK, uKick);
    vec4 snare = track(S_SNARE, uSnare);
    vec4 note = track(S_NOTE, uNote);

    float energy = mix(lv.x, uEnergy * alive, 1.0 - exp(-dt / 0.5));
    float bass = mix(lv.y, uBass * alive, 1.0 - exp(-dt / 0.25));

    // A riser's build-up, 0..1: the analyzer's lasting-noise level or,
    // earlier in a riser (before it is loud enough to count as noise),
    // treble with no bass under it, so it grows over the whole riser.
    // Drums hold it down, and while a kick lands it falls at once: the
    // drop's first beat releases it.
    float hiss = uTreble * (1.0 - smoothstep(0.25, 0.5, bass));
    float target = max(uNoise, 0.75 * hiss) * alive * mix(0.25, 1.0, smoothstep(0.3, 1.0, kick.r));
    float tau = target > mo.y ? 0.25 : (kick.r < 0.3 ? 0.08 : 0.3);
    float build = mix(mo.y, target, 1.0 - exp(-dt / tau));
    // How much riser the latest kick released (the drop's first kick
    // jumps to light speed).
    float release = kick.r == 0.0 ? mo.y : mo.w;
    // After a riser the flight stays faster and more open for a while (the
    // drop looks different from a groove that had no build-up).
    float open = max(mo.z * exp(-dt / 12.0), build);

    // Cruising speed follows the loudness, smoothed so it does not jitter;
    // each kick lurches forward on top, at once.
    float cruiseTarget = ((0.25 + 1.5 * energy * energy + 0.5 * bass) * alive + 0.12) * p_speed
                       + (2.2 * build + 1.0 * open) * p_speed;
    float cruise = mix(f0.z, cruiseTarget, 1.0 - exp(-dt / 0.35));
    float lurch = 6.0 * hsWarp(kick, vec4(0.0, 0.0, open, release));
    float speed = cruise + lurch;
    float travel = mod(f0.x + speed * dt, HS_DEPTH);

    // The field turns slowly with the music, and faster for a while after a
    // riser (the flight corkscrews); each snare twists it a little, one way
    // and then the other, or after a riser always the way it corkscrews (so
    // a snare never undoes the spiral). The way is chosen as the snare
    // lands and kept until the next one.
    float sDir = lv.z == 0.0 ? 1.0 : lv.z;
    if (snare.r == 0.0) {
        sDir = open > 0.15 ? 1.0 : (mod(snare.a, 2.0) < 0.5 ? 1.0 : -1.0);
    }
    float twistRate = sDir * 1.4 * hsHit(snare, 0.15);
    float roll = mod(f0.w + dt * (0.015 * uMusicRate * alive + 0.08 * mo.z + twistRate), TAU);

    if (uFrame < 0.5) {
        travel = 0.0;
        cruise = 0.3;
        speed = 0.3;
        roll = 0.0;
        build = 0.0;
        open = 0.0;
        release = 0.0;
    }

    if (i == S_FLIGHT) {
        fragColor = vec4(travel, speed, cruise, roll);
    } else if (i == S_MOTION) {
        // Heading: slow, so the flight turns rather than jerks.
        float steer = uFrame < 0.5 ? 0.0 : mo.x;
        steer = mix(steer, uBalance, 1.0 - exp(-dt / 0.6));
        fragColor = vec4(steer, build, open, release);
    } else if (i == S_KICK) {
        fragColor = kick;
    } else if (i == S_SNARE) {
        fragColor = snare;
    } else if (i == S_HAT) {
        fragColor = track(S_HAT, uHat);
    } else if (i == S_NOTE) {
        fragColor = note;
    } else if (i == S_LEVELS) {
        fragColor = vec4(energy, bass, uFrame < 0.5 ? 1.0 : sDir, 0.0);
    } else {
        // Beacons: each note takes the next slot. The beacon is lit a little
        // ahead and drifts towards you with the cruise (beacons.vert), not
        // with the kicks' lurches, so a melody is not flung off the screen.
        vec4 b = hsState(i);
        b.z = min(b.z + dt, 100.0);
        if (note.r == 0.0 && i - S_BEACONS == int(mod(note.a, float(BEACONS)))) {
            b = vec4(1.8, hsKey(uNotePitch), 0.0, note.b);
        }
        if (uFrame < 0.5) {
            b = vec4(0.0, 0.0, 100.0, 0.0);
        }
        fragColor = b;
    }
}
