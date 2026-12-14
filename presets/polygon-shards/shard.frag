// Polygon Shards facet: translucent fill with exact, anti-aliased edges and
// a bright rim line (distances to the three screen-space edges, in pixels).
in vec3 vBary;
flat in vec2 vA;
flat in vec2 vB;
flat in vec2 vC;
flat in vec4 vFill;
flat in vec3 vEdge;

// Signed distance (pixels) from p to edge a->b, positive inside for the
// triangle's winding `w` (+1 or -1).
float edgeDist(vec2 p, vec2 a, vec2 b, float w) {
    vec2 e = b - a;
    float l = length(e);
    if (l < 1e-4) {
        return 1e4;
    }
    return w * (e.x * (p.y - a.y) - e.y * (p.x - a.x)) / l;
}

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 ab = vB - vA;
    vec2 ac = vC - vA;
    float area = ab.x * ac.y - ab.y * ac.x;
    if (abs(area) < 0.5) {
        discard;   // degenerate (edge-on) facet
    }
    float w = sign(area);
    float d = min(edgeDist(p, vA, vB, w), min(edgeDist(p, vB, vC, w), edgeDist(p, vC, vA, w)));
    float cover = clamp(d + 0.5, 0.0, 1.0);
    if (cover <= 0.0) {
        discard;
    }
    float rim = clamp(1.6 - abs(d - 0.8), 0.0, 1.0);   // ~1.5 px line along the edges
    vec3 rgb = vFill.rgb * cover + vEdge * rim * 0.5;
    float a = vFill.a * cover + rim * 0.35 * luma(vEdge);
    fragColor = vec4(rgb, clamp(a, 0.0, 1.0));
}
