// Profile lookups, for passes that read the profile buffer.
#include "ridge.glsl"

// Line k's height, slope (per unit of d) and white-hot accent at distance
// d (0 = centre, 1 = edge), from one filtered read of the profile buffer.
vec3 profileAt(float d, int k) {
    vec2 uv = vec2(sl_texelCoord(clamp(d, 0.0, 1.0), float(PROFILE_TEXELS)), (float(k) + 0.5) / float(PROFILE_TEXELS));
    return texture(profile, uv).rgb;
}
