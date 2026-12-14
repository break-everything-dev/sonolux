// Smoothed waveform (r = left, g = right): a dense Gaussian (sigma 3.5
// samples) over every sample. The shape pass reads this instead of the raw
// waveform, so its sparse wide-mean taps can't alias fine zigzags back in.
#include "circle.glsl"

void main() {
    int i = int(gl_FragCoord.x);
    vec2 sum = vec2(0.0);
    float norm = 0.0;
    for (int o = -9; o <= 9; o++) {
        float u = float(o) / 3.5;
        float w = exp(-0.5 * u * u);
        sum += w * texelFetch(uWaveform, ivec2(clamp(i + o, 0, 1023), 0), 0).rg;
        norm += w;
    }
    fragColor = vec4(sum / norm, 0.0, 1.0);
}
