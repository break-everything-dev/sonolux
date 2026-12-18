// Edge Glow: positions round the frame. `u` runs 0..1 anticlockwise from
// the bottom-left corner, a quarter per edge: bottom (left to right), right
// (bottom to top), top (right to left), left (top to bottom), so it is
// continuous round the corners and `wrap = "repeat"` joins its ends.

// The point of the frame at u, in 0..1 screen coordinates (y up).
vec2 framePoint(float u) {
    float e = floor(fract(u) * 4.0);
    float t = fract(u * 4.0);
    if (e < 0.5) return vec2(t, 0.0);
    if (e < 1.5) return vec2(1.0, t);
    if (e < 2.5) return vec2(1.0 - t, 1.0);
    return vec2(0.0, 1.0 - t);
}

// u of the nearest point on each edge for screen position q (0..1):
// bottom, right, top, left.
vec4 frameU(vec2 q) {
    return vec4(0.25 * q.x, 0.25 + 0.25 * q.y, 0.5 + 0.25 * (1.0 - q.x), 0.75 + 0.25 * (1.0 - q.y));
}
