// Deflection signals for each waveform sample: a light smoothing (no
// hiss on the trace) minus most of a wide local mean (the bass, which
// would otherwise stretch everything into one tall needle).
//
// Like a scope's trigger, a note snaps the trace to the new sound at once;
// as a riser builds, the trace follows the sound ever more closely, so the
// static churns faster.
#include "phosphor.glsl"

float channel(float x, bool left) {
    vec2 s = texture(uWaveform, vec2(sl_texelCoord(x, 1024.0), 0.5)).rg;
    return left ? s.r : s.g;
}

float deflection(float x, bool left) {
    const float S = 1.0 / 1023.0;
    float narrow = 0.0;
    float nn = 0.0;
    // Gaussian, sigma 2.5 samples: smooth loops instead of hissy scribbles.
    for (int k = -6; k <= 6; k++) {
        float w = exp(-0.5 * float(k * k) / 6.25);
        narrow += w * channel(x + float(k) * S, left);
        nn += w;
    }
    // Wide mean: sigma ~36 samples, taps every 3 samples.
    float wide = 0.0;
    float wn = 0.0;
    for (int k = -18; k <= 18; k++) {
        float o = float(k) * 3.0;
        float w = exp(-0.5 * o * o / (36.0 * 36.0));
        wide += w * channel(x + o * S, left);
        wn += w;
    }
    return narrow / nn - 0.8 * wide / wn;
}

void main() {
    int k = int(gl_FragCoord.x);
    float x = float(k) / 1023.0;
    vec2 now = vec2(deflection(x, true), deflection(x, false));
    // Ease towards the new trace (~50 ms) so it moves instead of jumping to
    // a completely new shape every frame (a whole-trace jitter that reads
    // as flicker). A note re-triggers it, unless a drum lands with it (a
    // drum's raw burst would fill the screen).
    vec2 prev = texelFetch(deflect, ivec2(k, 0), 0).rg;
    float ease = 1.0 - exp(-clamp(uDelta, 0.0, 0.1) / (0.05 * (1.0 - 0.8 * riserWind())));
    bool drum = evGet(EV_KICK).r < 0.1 || evGet(EV_SNARE).r < 0.1;
    if (evGet(EV_NOTE).r == 0.0 && !drum) {
        ease = max(ease, 0.85);
    }
    if (uFrame < 0.5) {
        ease = 1.0;
    }
    fragColor = vec4(mix(prev, now, ease), 0.0, 1.0);
}
