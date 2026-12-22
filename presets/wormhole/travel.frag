// Wormhole state, one texel per slot (layout in wormhole.glsl).
//
// Texel 0 integrates the travelled distance: speed follows the smoothed
// energy, so quiet passages drift and drops rush, and a riser's build-up
// (texel 5) winds the speed and the roll up into the drop.
// Texels 1-4 track the kick, snare, hi-hat and note pulses, so each hit is
// one clean event at any frame rate. The lamp texels remember where on the
// wall the last few notes lit a lamp, and their pitch.
#include "wormhole.glsl"

// A hit tracker: (seconds since the last hit, the pulse last frame,
// strength of the last hit, hits so far). A hit is a jump in the pulse,
// which otherwise only decays.
vec4 track(int i, float pulse, float jump) {
    vec4 prev = texelFetch(travel, ivec2(i, 0), 0);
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

void main() {
    int i = int(gl_FragCoord.x);
    float dt = clamp(uDelta, 0.0, 0.1);
    float alive = 1.0 - uSilence;
    vec4 t0 = texelFetch(travel, ivec2(S_TRAVEL, 0), 0);
    vec4 mo = texelFetch(travel, ivec2(S_MOTION, 0), 0);
    vec4 kick = track(S_KICK, uKick, 0.2);
    // A note's pulse can still be high when the next one comes (a fast
    // run), so a smaller jump counts.
    vec4 note = track(S_NOTE, uNote, 0.08);

    float energy = mix(t0.y, uEnergy * alive, 1.0 - exp(-dt / 0.5));
    float bass = mix(t0.z, uBass * alive, 1.0 - exp(-dt / 0.25));
    // A riser's build-up, 0..1: the analyzer's lasting-noise level or,
    // earlier in a riser (before it is loud enough to count as noise),
    // treble with no bass under it, so it grows over the whole riser.
    // Drums hold it down, and while a kick lands it falls at once: the
    // drop's first beat clears it.
    float hiss = uTreble * (1.0 - smoothstep(0.25, 0.5, bass));
    float target = max(uNoise, 0.75 * hiss) * alive * mix(0.25, 1.0, smoothstep(0.3, 1.0, kick.r));
    float tau = target > mo.y ? 0.25 : (kick.r < 0.3 ? 0.08 : 0.3);
    float build = mix(mo.y, target, 1.0 - exp(-dt / tau));
    // After a riser the tunnel stays open and hazy for a while (the drop
    // looks different from a groove that had no build-up).
    float open = max(mo.z * exp(-dt / 10.0), build);
    float speed = travelSpeed(energy, build);
    float dist = mod(t0.x + dt * speed, PERIOD);
    // The tunnel rolls slowly, a little faster with the mids, and spins up
    // as a riser builds.
    float roll = mod(t0.w + dt * p_twist * (0.05 + 0.25 * uMid * alive + 1.5 * build), TAU);
    if (uFrame < 0.5) {
        dist = 0.0;
        roll = 0.0;
        build = 0.0;
        open = 0.0;
    }

    if (i == S_TRAVEL) {
        fragColor = vec4(dist, energy, bass, roll);
    } else if (i == S_KICK) {
        fragColor = kick;
    } else if (i == S_SNARE) {
        fragColor = track(S_SNARE, uSnare, 0.2);
    } else if (i == S_HAT) {
        fragColor = track(S_HAT, uHat, 0.2);
    } else if (i == S_NOTE) {
        fragColor = note;
    } else if (i == S_MOTION) {
        fragColor = vec4(speed, build, open, 0.0);
    } else {
        // Lamps: each note takes the next slot. The lamp is lit on the wall
        // a little ahead (further at speed, so it does not rush past at
        // once) and stays there, so the tunnel carries it towards you.
        vec4 lamp = texelFetch(travel, ivec2(i, 0), 0);
        lamp.z = min(lamp.z + dt, 100.0);
        if (note.r == 0.0 && i - S_LAMPS == int(mod(note.a, float(LAMPS)))) {
            lamp = vec4(mod(dist + 2.2 + 0.18 * speed, PERIOD), noteKey(uNotePitch), 0.0, note.b);
        }
        if (uFrame < 0.5) {
            lamp = vec4(0.0, 0.0, 100.0, 0.0);
        }
        fragColor = lamp;
    }
}
