// Nebula Clouds composite: stars behind the gas (dimmed by its
// transmittance), the upsampled gas light, and the occasional bright star
// glinting in front.
#include "nebula.glsl"

float starLayer(vec2 frag, float cellPx, float density, float seed) {
    vec2 c = floor(frag / cellPx);
    if (hash12(c + seed) > density) {
        return 0.0;
    }
    vec2 pos = (c + 0.25 + 0.5 * hash22(c + seed + 3.1)) * cellPx;
    float r = 0.6 * uResolution.y / 540.0 + 0.25;
    float b = pow(hash12(c + seed + 7.7), 3.0);
    float tw = 1.0 + uTreble * 0.8 * sin(uTime * (3.0 + 5.0 * b) + c.x * 1.7 + c.y);
    return exp(-dot(frag - pos, frag - pos) / (r * r)) * (0.08 + 0.6 * b) * tw;
}

void main() {
    vec2 uv = gl_FragCoord.xy / uResolution;
    vec4 g = texture(gas, uv);
    float px = uResolution.y / 540.0;
    // Background stars drift slowly (parallax-free: they are very far).
    vec2 f = gl_FragCoord.xy + vec2(nebTravel() * 2.0 * px, 0.0);
    float stars = starLayer(f, 8.0 * px, 0.12, 1.0) + starLayer(f, 23.0 * px, 0.25, 5.0) * 1.5;
    vec3 bg = palette(0.02) * 0.5 + mix(palette(0.85), vec3(1.0), 0.6) * stars;
    vec3 col = bg * g.a + g.rgb;
    fragColor = vec4(col, 1.0);
}
