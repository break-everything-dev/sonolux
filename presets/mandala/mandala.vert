// Mandala: one quad around the centre (the window/full-screen backdrop
// covers the whole surface instead).

out vec2 vPx;   // px from the centre

float mandalaRadius() {
    return 0.47 * min(uResolution.x, uResolution.y) * p_size;
}

void main() {
    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1)) * 2.0 - 1.0;
    vec2 half_size = uTransparent > 0.5 ? vec2(mandalaRadius() * 1.12 + 8.0) : 0.5 * uResolution;
    vPx = corner * half_size;
    gl_Position = vec4((0.5 * uResolution + vPx) / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
