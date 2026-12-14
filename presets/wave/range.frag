// Wave range: for each line point, the lowest and highest curve value
// within the line pass's search window (r, g = left; b, a = right). The
// line pass uses it to skip pixels the line and its glow can't reach.
#include "wave.glsl"

void main() {
    int k = int(gl_FragCoord.x);
    int stride = curveStride();
    int base = (k / stride) * stride;
    int r = (curveWindow() + 1) * stride;
    vec4 mm = vec4(1e4, -1e4, 1e4, -1e4);
    for (int j = base - r; j <= base + r; j++) {
        vec2 v = texelFetch(curve, ivec2(clamp(j, 0, CURVE_POINTS - 1), 0), 0).rg;
        mm = vec4(min(mm.x, v.x), max(mm.y, v.x), min(mm.z, v.y), max(mm.w, v.y));
    }
    fragColor = mm;
}
