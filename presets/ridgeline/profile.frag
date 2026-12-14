// Ridge heights: texel (i, k) is line k's height at distance i / 127 from
// the plot's centre (0) to its edge (1). Line k shows the spectrum from
// k / (n - 1) of the history ago; the bass sits in the middle and the
// treble tapers into flat shoulders. Smoothed across bins so each line is
// a soft range of hills rather than a comb of spikes.
#include "ridge.glsl"

// The spectrum occupies the central part of each line.
const float ACTIVE = 0.66;
// The very top of the analysed range is usually empty; stop a bit short.
const float SPAN = 0.88;

void main() {
    int i = int(gl_FragCoord.x);
    int k = int(gl_FragCoord.y);
    int n = lineCount();
    if (k >= n) {
        fragColor = vec4(0.0);
        return;
    }
    float age = float(k) / float(n - 1);
    float d = float(i) / float(PROFILE_TEXELS - 1);
    float f = d / ACTIVE;
    float h = 0.0;
    if (f < 1.06) {
        // Gaussian (sigma 8 bins), taps every 2 bins: the history texture's
        // linear filter averages the bins in between.
        float x = clamp(f, 0.0, 1.0) * SPAN;
        const float BIN = 1.0 / 512.0;
        float sum = 0.0;
        float norm = 0.0;
        for (int j = -9; j <= 9; j++) {
            float o = float(j) * 2.0;
            float w = exp(-0.5 * o * o / 64.0);
            sum += w * history(clamp(x + o * BIN, 0.0, 1.0), age);
            norm += w;
        }
        float v = sum / norm * (0.8 + 0.7 * f);
        // Peaks gather in the middle, like the pulsar plot: the centre is
        // emphasised and the treble tapers into the shoulders.
        float window = (1.0 - smoothstep(0.6, 1.0, f)) * mix(0.55, 1.0, exp(-f * f * 3.0));
        h = pow(clamp(v * 1.2, 0.0, 3.0), 1.7) * window;
    }
    // A whisper of texture on the flat shoulders, from the treble.
    float grain = history(0.55 + 0.35 * fract(d * 7.3 + float(k) * 0.37), age);
    h += 0.035 * grain * smoothstep(0.5, 0.9, f);
    // Soft ceiling at 1: the main pass relies on lines never rising above
    // their amplitude.
    h = 1.0 - exp(-1.3 * h);
    fragColor = vec4(h, 0.0, 0.0, 1.0);
}
