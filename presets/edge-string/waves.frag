// Edge String, pass 2 (many steps a frame): the wave equation on a closed
// string of 1024 points round the frame (t of edge.glsl), with damping
// (stronger for fine ripples, as in a real string, so kinks stay clean)
// and a weak pull back to rest. Waves run about 0.4 of the way round the
// frame a second whatever the frame rate, faster while a riser pulls the
// string taut. On the last step of a frame (so the line shows each pluck
// whole on the frame of its hit) the music plucks it, each kind of hit in
// its own place and way, on the one frame the hit starts:
// * kick: a broad, deep pluck in the bottom edge (where the bass sits),
//   nearer the speaker the sound comes from; it splits into two waves
//   that run round the frame;
// * snare: a sharp kink snapped into both sides at once, with a glint;
// * hi-hat: a tiny tick and a glint near a top corner, left and right in
//   turn;
// * note: a small pluck in the top edge where its pitch sits (low left,
//   high right), lit in its colour;
// * the drop's first kick: all four sides plucked at once.
// Every pluck moves the string without pushing it (it starts still), and
// is shaped with a shallow dip round it so the string never creeps in or
// out. The sound itself gently shakes the middle of each side (left
// speaker, left side).
//
// wire: r = displacement now, g = the step before, b = white light of
// drum glints, a = a note's light (its colour comes from where it is).
#include "string.glsl"

const int N = 1024;

// Signed distance from t to p round the loop, in points.
float loopDist(float t, float p) {
    return (fract(t - p + 0.5) - 0.5) * float(N);
}

// A round pluck `w` points wide, with a wide shallow dip round it that
// cancels its area.
float bump(float d, float w) {
    return exp(-0.5 * d * d / (w * w)) - exp(-0.5 * d * d / (9.0 * w * w)) / 3.0;
}

// A sharp, pointed kink (a snap), with the same kind of dip.
float kink(float d, float w) {
    float w2 = 4.0 * w;
    return exp(-abs(d) / w) - (2.0 * w / (w2 * 2.5066)) * exp(-0.5 * d * d / (w2 * w2));
}

// A soft spot of light `w` points wide.
float spot(float d, float w) {
    return exp(-0.5 * d * d / (w * w));
}

void main() {
    int i = int(gl_FragCoord.x);
    vec4 c = texelFetch(wire, ivec2(i, 0), 0);
    vec2 left = texelFetch(wire, ivec2((i + N - 1) % N, 0), 0).rg;
    vec2 right = texelFetch(wire, ivec2((i + 1) % N, 0), 0).rg;
    if (uFrame < 0.5) {
        c = vec4(0.0);
        left = vec2(0.0);
        right = vec2(0.0);
    }
    float h = c.r;
    float prev = c.g;
    float light = c.b;
    float noteLight = c.a;

    vec4 rs = musicAt(S_RISER);
    float tension = riserTension(rs);
    float frameDt = clamp(uDelta, 0.0, 0.1);
    float dt = frameDt / float(max(uRepeatCount, 1));
    // Speed in points per step (stable below 1 point a step).
    float cs = 0.4 * float(N) * (1.0 + 0.7 * tension) * dt;
    float c2 = min(cs * cs, 0.9);
    // Amplitude dies down at `rate` per second (after a drop the string
    // rings more freely), fine ripples much sooner (`visc`, a damping of
    // the velocity's curvature); a weak spring pulls the string back to
    // rest.
    float rate = mix(0.4, 3.0, p_damping) * (1.0 - 0.35 * dropOpen(rs));
    float damp = 1.0 - exp(-2.0 * rate * dt);
    float visc = min(10.0 * dt, 0.2);
    float spring = 4.0 * dt * dt;
    float vel = h - prev;
    float lapVel = (left.x - left.y) - 2.0 * vel + (right.x - right.y);
    float next = h + vel * (1.0 - damp) + visc * lapVel + c2 * (left.x - 2.0 * h + right.x) - spring * h;

    if (uRepeatIndex == uRepeatCount - 1) {
        float t = (float(i) + 0.5) / float(N);
        vec2 res = uOutputResolution;
        float alive = 1.0 - uSilence;
        float g = p_pluck * alive;
        float boost = 1.0 + 0.3 * dropOpen(rs);
        light *= exp(-frameDt / 0.16);
        noteLight *= exp(-frameDt / 0.5);
        float pluck = 0.0;

        vec4 kick = musicAt(S_KICK);
        if (hitNow(kick)) {
            float x = 0.5 + 0.3 * (hash11(kick.a * 1.618 + uSeed * 7.0) - 0.5);
            float d = loopDist(t, sideT(0, followSound(x, uBalance), res));
            pluck += bump(d, 15.0) * (0.7 + 0.9 * kick.b) * boost * g;
            light += 0.4 * kick.b * spot(d, 22.0);
            // The drop: the first kick after a riser releases the string
            // all round the frame.
            float release = dropRelease(rs);
            if (release > 0.05) {
                for (int s = 0; s < 4; s++) {
                    float ds = loopDist(t, sideT(s, 0.5, res));
                    pluck += bump(ds, 18.0) * 1.2 * release * g;
                    light += 0.7 * release * spot(ds, 40.0);
                }
            }
        }

        vec4 snare = musicAt(S_SNARE);
        if (hitNow(snare)) {
            float y = 0.5 + 0.24 * (hash11(snare.a * 2.71 + uSeed * 3.0) - 0.5);
            float dl = loopDist(t, sideT(3, y, res));
            float dr = loopDist(t, sideT(1, y, res));
            float a = (0.6 + 0.8 * snare.b) * boost * g;
            pluck += (kink(dl, 3.0) + kink(dr, 3.0)) * a;
            light += (0.5 + 0.6 * snare.b) * (spot(dl, 10.0) + spot(dr, 10.0)) * alive;
        }

        vec4 hat = musicAt(S_HAT);
        if (hitNow(hat)) {
            float x = 0.04 + 0.09 * hash11(hat.a * 3.3 + uSeed * 5.0);
            x = mod(hat.a, 2.0) < 1.0 ? x : 1.0 - x;
            float d = loopDist(t, sideT(2, x, res));
            pluck += bump(d, 2.2) * (0.25 + 0.35 * hat.b) * p_shimmer * alive;
            light += (0.4 + 0.6 * hat.b) * spot(d, 5.0) * min(p_shimmer, 1.0) * alive;
        }

        vec4 note = musicAt(S_NOTE);
        if (hitNow(note)) {
            float d = loopDist(t, sideT(2, noteX(uNotePitch), res));
            pluck += bump(d, 6.0) * (0.6 + 0.7 * note.b) * boost * g;
            noteLight = max(noteLight, (0.75 + 0.25 * note.b) * spot(d, 16.0) * alive);
        }

        // The sound: each speaker's waveform gently shakes its side, so the
        // string keeps a little life between hits.
        float sideL = sideT(3, 0.5, res);
        float sideR = sideT(1, 0.5, res);
        float dl = loopDist(t, sideL);
        float dr = loopDist(t, sideR);
        float shake = (spot(dl, 21.0) * waveHL(0.5) * uEnergyL
            + spot(dr, 21.0) * waveHR(0.5) * uEnergyR) * p_drive * 0.015;

        // A pluck sets the string's shape at once: added to this step and
        // the one before, it starts still and splits into two waves.
        next += pluck + shake * alive;
        h += pluck;
    }
    fragColor = vec4(clamp(next, -4.0, 4.0), clamp(h, -4.0, 4.0), min(light, 2.0), min(noteLight, 1.0));
}
