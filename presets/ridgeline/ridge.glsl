// Shared by the ridgeline shaders.

// Profiles are stored at this resolution, centre (texel 0) to edge.
const int PROFILE_TEXELS = 128;

int lineCount() {
    return clamp(p_lines, 2, 128);
}

// Lines further back are drawn narrower (gentle perspective): width scale
// of line k at depth t = k / (n - 1).
float lineNarrow(float t) {
    return 1.0 - 0.16 * t;
}
