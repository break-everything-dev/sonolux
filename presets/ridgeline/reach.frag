// Reach: the tallest profile height of any line at each column of the plot
// (x across the front line's width), dilated by one column either side so
// filtered reads never underestimate it. The main pass uses it to skip
// lines that can't reach a pixel.
#include "lookup.glsl"

void main() {
    float x = (gl_FragCoord.x) / uResolution.x;   // texel centre, 0..1
    int n = lineCount();
    float dx = 1.0 / uResolution.x;
    float m = 0.0;
    for (int k = 0; k < n; k++) {
        float narrow = lineNarrow(float(k) / float(n - 1));
        for (int j = -1; j <= 1; j++) {
            float d = abs(x + float(j) * dx - 0.5) / narrow * 2.0;
            m = max(m, profileAt(d, k).r);
        }
    }
    fragColor = vec4(m, 0.0, 0.0, 1.0);
}
