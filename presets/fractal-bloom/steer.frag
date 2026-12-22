// Fractal Bloom steering, two texels.
//
// Texel 0: (t, s, zoom, rotation). The Julia parameter c rides near the
// main cardioid of the Mandelbrot set, c = s (e^{i2pi t}/2 - e^{i4pi t}/4).
// Near rational angles t = p/q the Julia set is a q-petalled flower. The
// music moves t slowly (mids nudge it), the bass and energy press c
// towards the boundary (more intricate), and each kick pushes it outside
// (s > 1), where the set bursts into fractal dust before settling back:
// every beat makes new fractals.
//
// Texel 1: (last note pulse, note offset target, note offset, kick
// envelope). Each note nudges t by an amount set by its pitch (higher notes
// one way, lower the other) and pushes c out a little, so the petals shift
// and sprout detail with a melody, key by key, and drift back. The kick envelope jumps with each kick and fades in about
// 0.3 s; it drives the burst.
void main() {
    vec4 st = texelFetch(seed, ivec2(0, 0), 0);
    vec4 ev = texelFetch(seed, ivec2(1, 0), 0);
    float dt = min(uDelta, 0.1);
    float T = uMusicTime * p_speed;
    if (uFrame < 0.5) {
        st = vec4(0.3, 0.97, 1.0, uSeed * TAU);
        ev = vec4(0.0);
    }

    // Events.
    float target = ev.g * exp(-dt / 0.6);
    if (uNote > ev.r + 0.2) {
        target = 0.015 * clamp((uNotePitch - 0.47) / 0.08, -1.0, 1.0) * (0.5 + 0.5 * uNote);
    }
    float offset = mix(ev.b, target, 1.0 - exp(-dt / 0.08));
    float kickEnv = max(ev.a * exp(-dt / 0.3), uKick);

    float sweep = 0.5 + 0.5 * sin(T * 0.1 + uSeed * 6.0);
    float t = 0.22 + 0.26 * sweep + 0.04 * (uMid - 0.3) + 0.015 * sin(T * 0.23);
    // Calm: just inside the cardioid (a connected, softly petalled set).
    // Loud: pushed out into the bulbs and beyond (many-armed flowers and
    // glittering dust). Each kick adds a short push out, each note a
    // smaller one, so a key press also grows a little fractal detail.
    float s = 0.99 + 0.012 * uBass + 0.045 * uEnergy * uEnergy
            + 0.035 * p_burst * kickEnv * kickEnv * smoothstep(0.15, 0.5, uEnergy)
            + 0.005 * p_burst * uNote;
    s = mix(s, 0.985, uSilence);
    float zoom = 1.0 + 0.18 * sin(T * 0.06) + 0.08 * uBass;

    float th = mix(st.r, t, 1.0 - exp(-dt / 0.6));
    float sc = mix(st.g, s, 1.0 - exp(-dt / (s > st.g ? 0.06 : 0.35)));
    float zm = mix(st.b, zoom, 1.0 - exp(-dt / 0.5));
    float rotA = mod(st.a + dt * (0.03 + 0.12 * uEnergy) * p_speed, TAU);
    fragColor = gl_FragCoord.x < 1.0 ? vec4(th, sc, zm, rotA) : vec4(uNote, target, offset, kickEnv);
}
