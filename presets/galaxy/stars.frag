// Galaxy stars: sub-pixel gaussian dots (no shimmer as they drift), plus
// soft four-point diffraction spikes on the brightest stars.
in vec3 vColor;
flat in float vSigma;
flat in float vSpike;
flat in float vSize;

void main() {
    vec2 d = (gl_PointCoord - 0.5) * vSize;   // pixels from the star centre
    float r2 = dot(d, d);
    float core = exp(-r2 / (2.0 * vSigma * vSigma));
    float spike = 0.0;
    if (vSpike > 0.0) {
        vec2 ad = abs(d);
        float len = vSize * 0.5;
        float sx = exp(-ad.y / (0.45 * vSigma)) * pow(max(1.0 - ad.x / len, 0.0), 2.0);
        float sy = exp(-ad.x / (0.45 * vSigma)) * pow(max(1.0 - ad.y / len, 0.0), 2.0);
        spike = (sx + sy) * 0.35 * vSpike;
    }
    float k = core + spike;
    if (k < 0.002) {
        discard;
    }
    fragColor = vec4(vColor * k, 0.0);
}
