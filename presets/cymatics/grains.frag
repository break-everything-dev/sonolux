in vec3 vColor;
flat in float vSigma;
flat in float vSize;

void main() {
    vec2 d = (gl_PointCoord - 0.5) * vSize;
    float k = exp(-dot(d, d) / (2.0 * vSigma * vSigma));
    fragColor = vec4(vColor * k, 0.0);
}
