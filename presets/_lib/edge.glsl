// Sonolux shader library (MIT): positions round the frame of the screen, for
// the edge visualizations (Edge Glow, Edge Current, Edge Bars, Edge String).
// Include with #include "edge.glsl".
//
// Two ways to say where on the frame a point is:
// * u (0..1, a quarter per edge), anticlockwise from the bottom-left corner:
//   bottom (left to right), right (bottom to top), top (right to left), left
//   (top to bottom). Continuous round the corners; `wrap = "repeat"` buffers
//   join its ends. Good for things laid out per side.
// * t (0..1 of the perimeter's length), the same way round, but uniform in
//   pixels. Good for things that travel or repeat evenly.
// In a pass drawing into a buffer, pass uOutputResolution as `res`.

// The point of the frame at u, in 0..1 screen coordinates (y up).
vec2 framePoint(float u) {
    float e = floor(fract(u) * 4.0);
    float f = fract(u * 4.0);
    if (e < 0.5) return vec2(f, 0.0);
    if (e < 1.5) return vec2(1.0, f);
    if (e < 2.5) return vec2(1.0 - f, 1.0);
    return vec2(0.0, 1.0 - f);
}

// u of the nearest point on each edge for screen position q (0..1):
// bottom, right, top, left.
vec4 frameU(vec2 q) {
    return vec4(0.25 * q.x, 0.25 + 0.25 * q.y, 0.5 + 0.25 * (1.0 - q.x), 0.75 + 0.25 * (1.0 - q.y));
}

// The log frequency a frame point (0..1 coordinates) shows: deep bass in the
// bottom corners, rising up the sides, treble along the top (stopping short
// of the last bins, which are often empty).
float frameFrequency(vec2 q) {
    float centre = 1.0 - abs(2.0 * q.x - 1.0);   // 0 at the sides, 1 mid-edge
    return mix(0.12 * centre, 0.9 - 0.15 * centre, q.y);
}

// The spectrum level at a frame point: its frequency, from the speaker on
// its side when `stereo` (left edge = left speaker, top and bottom blend).
float frameLevel(vec2 q, bool stereo) {
    float f = frameFrequency(q);
    float lo = f - 0.04;
    float hi = f + 0.04;
    return stereo ? mix(bandL(lo, hi), bandR(lo, hi), q.x) : band(lo, hi);
}

// Length of the frame's edge, pixels.
float edgePerimeter(vec2 res) {
    return 2.0 * (res.x + res.y);
}

// The nearest edge to pixel px: x = distance to it (pixels), y = t of the
// nearest point on it, z = which edge (0 bottom, 1 right, 2 top, 3 left),
// w = position along that edge in the direction of travel (pixels).
vec4 edgeNearest(vec2 px, vec2 res) {
    vec4 d = vec4(px.y, res.x - px.x, res.y - px.y, px.x);
    float m = min(min(d.x, d.y), min(d.z, d.w));
    float p = edgePerimeter(res);
    if (m == d.x) return vec4(m, px.x / p, 0.0, px.x);
    if (m == d.y) return vec4(m, (res.x + px.y) / p, 1.0, px.y);
    if (m == d.z) return vec4(m, (2.0 * res.x + res.y - px.x) / p, 2.0, res.x - px.x);
    return vec4(m, (2.0 * res.x + 2.0 * res.y - px.y) / p, 3.0, res.y - px.y);
}

// The point (pixels) at t on the frame's edge.
vec2 edgePoint(float t, vec2 res) {
    float s = fract(t) * edgePerimeter(res);
    if (s < res.x) return vec2(s, 0.0);
    s -= res.x;
    if (s < res.y) return vec2(res.x, s);
    s -= res.y;
    if (s < res.x) return vec2(res.x - s, res.y);
    s -= res.x;
    return vec2(0.0, res.y - s);
}

// t of the point on the other side of the screen (mirrored left to right).
float edgeMirror(float t, vec2 res) {
    vec2 p = edgePoint(t, res);
    return edgeNearest(vec2(res.x - p.x, p.y), res).y;
}
