// Edge String, pass 1 (six steps a frame): the wave equation on a closed
// string of 1024 points round the frame, with damping and a weak pull back
// to rest. Forces come in on the first step of each frame: the sound shakes
// the middle of each side (left speaker, left side), beats pluck it
// (pressed in over the beat pulse, at a place picked per beat and moved to
// the side of the sound), and the treble makes it tremble.
#include "edge.glsl"

const int N = 1024;

void main() {
    int i = int(gl_FragCoord.x);
    vec4 c = texelFetch(wire, ivec2(i, 0), 0);
    float left = texelFetch(wire, ivec2((i + N - 1) % N, 0), 0).r;
    float right = texelFetch(wire, ivec2((i + 1) % N, 0), 0).r;
    float h = c.r;
    float prev = c.g;
    // Waves travel at 0.65 points a step (stable below 1).
    float c2 = 0.42;
    float damp = mix(0.0004, 0.006, p_damping);
    float next = h + (h - prev) * (1.0 - damp) + c2 * (left - 2.0 * h + right) - 0.0008 * h;

    if (uRepeatIndex == 0) {
        float t = (float(i) + 0.5) / float(N);
        vec2 res = uOutputResolution;
        float alive = 1.0 - uSilence;
        // Where this beat plucks: random per beat, on the sound's side.
        float p = hash11(uBeatCount * 1.618 + uSeed * 7.0);
        float wrongSide = (edgePoint(p, res).x / res.x - 0.5) * uBalance < 0.0 ? 1.0 : 0.0;
        if (wrongSide > 0.5 && hash11(uBeatCount * 2.71 + uSeed) < abs(uBalance) * p_follow * 1.5) {
            p = edgeMirror(p, res);
        }
        float dist = abs(fract(t - p + 0.5) - 0.5) * float(N);   // points, round the loop
        float pluck = exp(-dist * dist / 300.0) * uBeat * (0.35 + 0.9 * uBass) * p_pluck * 0.22;
        // Alternate the direction per beat, so the string does not creep.
        pluck *= mod(uBeatCount, 2.0) < 1.0 ? 1.0 : -1.0;
        // The sound: each speaker's waveform shakes its side, so the string
        // keeps moving with any music, beats or not.
        float sideL = (2.0 * res.x + 1.5 * res.y) / edgePerimeter(res);
        float sideR = (res.x + 0.5 * res.y) / edgePerimeter(res);
        float dl = abs(fract(t - sideL + 0.5) - 0.5) * float(N);
        float dr = abs(fract(t - sideR + 0.5) - 0.5) * float(N);
        float shake = (exp(-dl * dl / 900.0) * waveHL(0.5) * uEnergyL
            + exp(-dr * dr / 900.0) * waveHR(0.5) * uEnergyR) * p_drive * 0.05;
        pluck += shake;
        float tremble = noise(vec2(t * 90.0, uTime * 5.0)) * uTreble * uTreble * p_shimmer * 0.012;
        next += (pluck + tremble) * alive;
    }
    fragColor = vec4(clamp(next, -4.0, 4.0), h, 0.0, 1.0);
}
