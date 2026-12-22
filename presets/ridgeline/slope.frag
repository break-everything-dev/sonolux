// Ridge profiles: height (r), its slope per unit of distance from the
// centre (g, central difference), how white-hot a fresh drum hit makes the
// line (b) and how brightly a fresh note lights it (a), so the main pass
// gets all four from one filtered read. The
// centre mirrors, so its slope is 0.
#include "ridge.glsl"

void main() {
    ivec2 p = ivec2(gl_FragCoord.xy);
    int last = PROFILE_TEXELS - 1;
    vec3 hh = texelFetch(heights, p, 0).rgb;
    float a = texelFetch(heights, ivec2(abs(p.x - 1), p.y), 0).r;
    float b = texelFetch(heights, ivec2(min(p.x + 1, last), p.y), 0).r;
    float span = p.x == 0 || p.x == last ? 1.0 : 2.0;
    float slope = p.x == 0 ? 0.0 : (b - a) / span * float(last);
    fragColor = vec4(hh.x, slope, hh.y, hh.z);
}
