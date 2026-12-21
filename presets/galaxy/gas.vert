// Galaxy gas and dust: large soft sprites that follow the same orbits as the
// stars. Glowing H II regions and dust only appear where orbits crowd (the
// arms); a faint diffuse layer fills the disk.
#include "galaxy.glsl"

out vec4 vValue;       // rgb = emission, a = dust
flat out float vSize;

void main() {
    int id = gl_InstanceID;
    float h0 = galHash(id, 11.3);
    float h1 = galHash(id, 12.9);
    float h2 = galHash(id, 13.7);
    float h3 = galHash(id, 14.1);
    float h4 = galHash(id, 15.5);

    float a = 0.06 - 0.33 * log(1.0 - 0.96 * h1);
    int kind = h0 < 0.3 ? 0 : (h0 < 0.6 ? 1 : 2);   // 0 = H II, 1 = dust, 2 = diffuse
    if (kind == 1) {
        a *= 0.965;   // dust lanes sit on the inner edge of the arms
    }
    float phi = galPhase(a, h2 * TAU);
    vec2 q = galEllipse(a, phi);
    float crowd = galCrowd(a, phi);
    float arm = smoothstep(1.0, 3.0, crowd);
    q += vec2(galGauss(h3, h4), galGauss(h4, h2)) * 0.015 * a;
    vec3 s = galProject(vec3(q, 0.0));
    gl_Position = vec4(s.x / uAspect, s.y, 0.0, 1.0);

    float px = uResolution.y;   // gas buffer pixels per screen unit (half-res)
    float size;
    vec4 v;
    float inner = smoothstep(0.05, 0.25, a);
    if (kind == 0) {
        float t = 0.4 + 0.12 * h3 + 0.1 * uMid;
        float glow = arm * arm * (0.05 + 0.12 * pow(h4, 2.0)) * inner;
        glow *= mix(1.0, 0.6, uSilence) * (0.75 + 0.6 * uLowMid) * (1.0 + 2.0 * galRing(a)) * (1.0 + 1.5 * uSnare);
        v = vec4(palette(clamp(t, 0.0, 1.0)) * glow, 0.0);
        size = (0.012 + 0.022 * h4) * px;
    } else if (kind == 1) {
        v = vec4(0.0, 0.0, 0.0, arm * (0.24 + 0.3 * h4) * inner);
        size = (0.025 + 0.035 * h3) * px;
    } else {
        float glow = (0.006 + 0.055 * arm) * exp(-a / 0.6) * inner * (0.8 + 0.5 * uEnergy);
        v = vec4(palette(0.38 + 0.15 * h3 + 0.08 * uMid) * glow, 0.0);
        size = (0.04 + 0.035 * h4) * px;
    }
    // Perspective size.
    size *= clamp(GAL_CAM_DIST / s.z, 0.7, 1.4) * galZoom() * 0.75;
    vValue = v;
    vSize = max(size, 2.0);
    gl_PointSize = vSize;
}
