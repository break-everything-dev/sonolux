// Edge Glow, pass 1: the level of every point round the frame, smoothed in
// time. Frequency rises with height (deep bass in the bottom corners,
// treble in the top ones, the sides in between), and the channel follows
// the side: left edge = left speaker, right edge = right, top and bottom
// blend across. Only 256 texels, so the full-screen pass stays cheap.
#include "frame.glsl"

void main() {
    float u = vUv.x;
    vec2 q = framePoint(u);
    float centre = 1.0 - abs(2.0 * q.x - 1.0);   // 0 at the sides, 1 mid-edge
    // Log frequency: 0..0.12 along the bottom, 0..0.9 up the sides, 0.9..0.75
    // along the top (the last bins are often empty).
    float f = mix(0.12 * centre, 0.9 - 0.15 * centre, q.y);
    float lo = f - 0.04;
    float hi = f + 0.04;
    float level = p_stereo ? mix(bandL(lo, hi), bandR(lo, hi), q.x) : band(lo, hi);
    float loud = p_stereo ? mix(uEnergyL, uEnergyR, q.x) : uEnergy;
    // Quiet bands still show (most music has far less treble than bass), and
    // the whole frame swells with the loudness of its side.
    float target = 0.55 * pow(clamp(level / 0.8, 0.0, 1.0), 0.8) + 0.3 * loud;

    // Sound coming from one side: that side brightens, the other dims, and a
    // brighter spot along the top and bottom moves towards it.
    vec4 prev = texture(levels, vUv);
    float bal = prev.b;
    float s = 2.0 * q.x - 1.0;                       // -1 left .. 1 right
    float playing = smoothstep(0.03, 0.3, prev.a);
    float onEdgeTB = step(0.5, abs(q.y - 0.5) * 2.0);
    float spot = exp(-pow((q.x - (0.5 + 0.45 * bal)) / 0.16, 2.0)) * abs(bal) * onEdgeTB;
    float near = max(s * bal, 0.0);
    float away = max(-s * bal, 0.0);
    target = target * (1.0 - 0.6 * p_follow * away) + p_follow * (0.6 * spot + 0.3 * near) * playing;
    target = clamp(target, 0.0, 1.5);

    // Rise faster than fall; `calm` stretches both. A side the sound has
    // just left fades faster, so a sound bouncing between the speakers is
    // not smeared across both.
    float tauUp = mix(0.02, 0.15, p_calm);
    float tauDown = mix(0.08, 0.6, p_calm) * (1.0 - 0.75 * away);
    float k = 1.0 - exp(-uDelta / (target > prev.r ? tauUp : tauDown));
    float r = mix(prev.r, target, k);
    float g = mix(prev.g, target, 1.0 - exp(-uDelta / 3.0));
    float balTarget = p_stereo ? uBalance : 0.0;
    float b = mix(prev.b, balTarget, 1.0 - exp(-uDelta / mix(0.015, 0.12, p_calm)));
    float a = mix(prev.a, uEnergy, 1.0 - exp(-uDelta / mix(0.05, 0.5, p_calm)));
    fragColor = vec4(r, g, b, a);
}
