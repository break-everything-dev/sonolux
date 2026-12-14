// Magnetosphere particles: each one is a short line from where it was last
// frame to where it is now, so fast particles draw continuous silk.
#include "magneto.glsl"

out vec3 vColor;

void main() {
    int i = gl_InstanceID;
    ivec2 tc = magTexel(i);
    vec4 p = texelFetch(pos, tc, 0);
    vec4 v = texelFetch(vel, tc, 0);
    float T = magTime();
    if (p.w <= 0.0) {
        // Just respawned: nothing to draw this frame.
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        vColor = vec3(0.0);
        return;
    }
    vec3 q = p.xyz;
    if (gl_VertexID == 0) {
        q -= v.xyz * magStep();
    }
    vec3 s = magProject(q, T);
    gl_Position = vec4(s.xy, 0.0, 1.0);

    int band = i % MAG_POLES;
    float speed = length(v.xyz);
    float h = hash11(float(i) * 0.73);
    // Colour by band, shifted along the loop (north/south halves differ).
    vec3 rel = p.xyz - magPole(band, T);
    float lat = dot(magAxis(band, T), rel) / max(length(rel), 1e-4);
    float t = 0.3 + 0.62 * (float(band) + h * 0.6) / float(MAG_POLES) + 0.07 * lat;
    vec3 col = palette(t);
    col = mix(col, vec3(1.0), smoothstep(1.0, 3.0, speed) * 0.5);
    // Fade in after respawn and out at the end of life; nearer = brighter.
    float life = smoothstep(0.0, 0.15, p.w) * smoothstep(1.4, 1.1, p.w);
    float depthK = clamp(3.5 / s.z, 0.6, 1.6);
    // Slow particles and the crowded dipole core would pile up light: dim them.
    float core = smoothstep(0.02, 0.1, length(p.xyz - magPole(band, T)));
    float k = 0.028 * smoothstep(0.05, 0.6, speed) * core * life * depthK;
    k *= 24576.0 / float(max(uInstanceCount, 1024)) * 0.7 + 0.3;
    // Beats: an eased brightness burst (about +30 %).
    vColor = col * k * (0.8 + 0.5 * magBand(band)) * (1.0 + 0.3 * magSwell());
}
