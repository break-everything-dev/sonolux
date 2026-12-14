// Backdrop: a full-surface quad in window / full-screen mode only.
#include "mirror.glsl"

out vec2 vPx;

void main() {
    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    vPx = corner * uResolution;
    gl_Position = uTransparent > 0.5 ? vec4(2.0, 2.0, 2.0, 1.0) : vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}
