// Galaxy gas: soft round blobs.
in vec4 vValue;
flat in float vSize;

void main() {
    vec2 d = gl_PointCoord - 0.5;
    float r2 = dot(d, d) * 4.0;   // 0 at centre, 1 at the sprite edge
    float k = exp(-r2 * 4.0) * (1.0 - r2);
    if (k <= 0.0) {
        discard;
    }
    fragColor = vValue * k;
}
