// Polygon Shards debris: small slivers drifting in a loose shell round the
// crystal; they fly wider and tumble faster while it is shattered.
#include "shards.glsl"

out vec3 vBary;
flat out vec2 vA;
flat out vec2 vB;
flat out vec2 vC;
flat out vec4 vFill;
flat out vec3 vEdge;

void main() {
    int id = gl_InstanceID;
    vec4 st = psState();
    float sep = st.r;
    vec3 h = hash33(vec3(float(id), 1.0, 2.0));
    vec3 g = hash33(vec3(float(id), 3.0, 4.0));
    // Orbit in a tilted ring-ish shell.
    float r = mix(1.7, 2.9, h.x) * (1.0 + 0.45 * sep);
    float ang = h.y * TAU + st.b * (0.25 + 0.5 * g.x) * (1.0 + sep);
    float y = (h.z - 0.5) * 2.2;
    vec3 cen = vec3(cos(ang) * r, y * (0.6 + 0.3 * sep), sin(ang) * r);
    float size = mix(0.05, 0.16, g.y * g.y);
    vec3 axis = normalize(g * 2.0 - 1.0 + vec3(1e-3));
    float spin = st.b * (1.0 + 3.0 * g.z) * (1.0 + 1.5 * sep);
    vec3 c0 = psRotate(vec3(0.0, 1.0, 0.0) * size, axis, spin);
    vec3 c1 = psRotate(vec3(0.87, -0.5, 0.2) * size * (0.6 + 0.6 * g.x), axis, spin);
    vec3 c2 = psRotate(vec3(-0.8, -0.6, -0.1) * size * (0.6 + 0.6 * h.x), axis, spin);
    vec3 n = normalize(cross(c1 - c0, c2 - c0));
    vec3 vs0 = psWorld(cen + c0) + vec3(0.0, 0.0, PS_CAM_Z);
    vec3 vs1 = psWorld(cen + c1) + vec3(0.0, 0.0, PS_CAM_Z);
    vec3 vs2 = psWorld(cen + c2) + vec3(0.0, 0.0, PS_CAM_Z);
    vec3 nv = psWorld(n);
    if (nv.z > 0.0) {
        nv = -nv;   // thin slivers: always show the lit side
    }

    vec2 sA = psPixels(vs0);
    vec2 sB = psPixels(vs1);
    vec2 sC = psPixels(vs2);
    vec2 sc = (sA + sB + sC) / 3.0;
    vec2 mine = gl_VertexID == 0 ? sA : (gl_VertexID == 1 ? sB : sC);
    vec2 grow = mine - sc;
    float gl = length(grow);
    mine += gl > 1e-3 ? grow / gl * 3.0 : vec2(0.0);
    gl_Position = vec4(mine / uResolution * 2.0 - 1.0, 0.0, 1.0);

    float depthFade = clamp(PS_CAM_Z / max(vs0.z, 0.5), 0.5, 1.3);
    float glint = uTreble * smoothstep(0.8, 1.0, sin(uTime * (2.0 + 4.0 * g.x) + h.y * 40.0)) * 0.8;
    vFill = psShade(nv, g.z, sep, glint) * depthFade * (0.55 + 0.45 * sep) * mix(1.0, 0.5, uSilence);
    vEdge = palette(0.85) * (0.3 + 0.4 * uEnergy) * depthFade * mix(1.0, 0.5, uSilence);
    vA = sA;
    vB = sB;
    vC = sC;
    vBary = vec3(gl_VertexID == 0, gl_VertexID == 1, gl_VertexID == 2);
}
