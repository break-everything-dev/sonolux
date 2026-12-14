// Warp Bloom, spark sprite: a soft round point with a hot centre.
in vec3 vColour;
in float vFade;
in float vGain;

void main() {
    vec2 d = gl_PointCoord * 2.0 - 1.0;
    float r2 = dot(d, d);
    float body = exp(-r2 * 3.5) * step(r2, 1.0);
    vec3 col = mix(vColour, vec3(1.0), 0.5 * exp(-r2 * 12.0)) * body * vFade * vGain * 1.6;
    fragColor = vec4(col, 0.0);
}
