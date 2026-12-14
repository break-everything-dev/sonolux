// Polygon Shards crystal: an icosahedron subdivided once (80 facets),
// pushed into an irregular gem by noise. Every facet carries its own
// shatter transform: out along its normal and spun about a random axis.
#include "shards.glsl"

out vec3 vBary;
flat out vec2 vA;
flat out vec2 vB;
flat out vec2 vC;
flat out vec4 vFill;
flat out vec3 vEdge;

const vec3 ICO_V[12] = vec3[](
    vec3(-1.0, 1.618034, 0.0), vec3(1.0, 1.618034, 0.0), vec3(-1.0, -1.618034, 0.0), vec3(1.0, -1.618034, 0.0),
    vec3(0.0, -1.0, 1.618034), vec3(0.0, 1.0, 1.618034), vec3(0.0, -1.0, -1.618034), vec3(0.0, 1.0, -1.618034),
    vec3(1.618034, 0.0, -1.0), vec3(1.618034, 0.0, 1.0), vec3(-1.618034, 0.0, -1.0), vec3(-1.618034, 0.0, 1.0));
const ivec3 ICO_F[20] = ivec3[](
    ivec3(0, 11, 5), ivec3(0, 5, 1), ivec3(0, 1, 7), ivec3(0, 7, 10), ivec3(0, 10, 11),
    ivec3(1, 5, 9), ivec3(5, 11, 4), ivec3(11, 10, 2), ivec3(10, 7, 6), ivec3(7, 1, 8),
    ivec3(3, 9, 4), ivec3(3, 4, 2), ivec3(3, 2, 6), ivec3(3, 6, 8), ivec3(3, 8, 9),
    ivec3(4, 9, 5), ivec3(2, 4, 11), ivec3(6, 2, 10), ivec3(8, 6, 7), ivec3(9, 8, 1));

// Crystal surface point for a direction: irregular radius, stretched tall.
vec3 gem(vec3 d) {
    d = normalize(d);
    float r = 1.0 + 0.24 * noise(d * 1.6 + uSeed * 10.0);
    return d * r * vec3(0.78, 1.3, 0.78) * (1.0 + 0.05 * uBass);
}

void main() {
    int id = gl_InstanceID;
    int f = id / 4;
    int sub = id % 4;
    ivec3 tri = ICO_F[f];
    vec3 a = ICO_V[tri.x];
    vec3 b = ICO_V[tri.y];
    vec3 c = ICO_V[tri.z];
    vec3 ab = a + b;
    vec3 bc = b + c;
    vec3 ca = c + a;
    vec3 p0;
    vec3 p1;
    vec3 p2;
    if (sub == 0) {
        p0 = a; p1 = ab; p2 = ca;
    } else if (sub == 1) {
        p0 = ab; p1 = b; p2 = bc;
    } else if (sub == 2) {
        p0 = ca; p1 = bc; p2 = c;
    } else {
        p0 = ab; p1 = bc; p2 = ca;
    }
    vec3 q0 = gem(p0);
    vec3 q1 = gem(p1);
    vec3 q2 = gem(p2);
    vec3 cen = (q0 + q1 + q2) / 3.0;
    vec3 n = normalize(cross(q1 - q0, q2 - q0));
    if (dot(n, cen) < 0.0) {
        n = -n;
    }

    // Shatter: push out along the normal, drift, and spin about the centre.
    vec4 st = psState();
    // Every kick makes the facets breathe out a touch (eased), even when the
    // music is not loud enough to shatter the crystal.
    float sep = st.r + 0.07 * easeOutCubic(uBeat) * uEnergy * p_shatter;
    vec3 h = hash33(vec3(float(id), 5.0, 9.0));
    vec3 axis = normalize(h * 2.0 - 1.0 + vec3(1e-3));
    float ang = sep * (1.2 + 2.5 * h.x) + sep * st.b * (h.y - 0.5) * 2.0;
    vec3 off = n * sep * (0.35 + 0.9 * h.z) + (h - 0.5) * sep * 0.5;
    vec3 corners[3] = vec3[](q0, q1, q2);
    vec3 nv = psWorld(psRotate(n, axis, ang));
    vec3 vs[3];
    for (int k = 0; k < 3; k++) {
        vec3 local = psRotate(corners[k] - cen, axis, ang);
        vs[k] = psWorld(cen + off + local) + vec3(0.0, 0.0, PS_CAM_Z);
    }

    // Screen corners (pixels) for exact anti-aliased edges in the fragment
    // shader; the drawn triangle is grown a little so edges can fade out.
    vec2 sA = psPixels(vs[0]);
    vec2 sB = psPixels(vs[1]);
    vec2 sC = psPixels(vs[2]);
    vec2 sc = (sA + sB + sC) / 3.0;
    vec2 mine = gl_VertexID == 0 ? sA : (gl_VertexID == 1 ? sB : sC);
    vec2 grow = mine - sc;
    float gl = length(grow);
    mine += gl > 1e-3 ? grow / gl * 3.0 : vec2(0.0);
    gl_Position = vec4(mine / uResolution * 2.0 - 1.0, 0.0, 1.0);

    float glint = uTreble * smoothstep(0.75, 1.0, sin(uTime * (2.0 + 3.0 * h.y) + h.z * 30.0)) * 0.6;
    vFill = psShade(nv, h.x, sep, glint) * mix(1.0, 0.55, uSilence);
    vEdge = palette(0.88) * (0.35 + 0.4 * uEnergy + 0.5 * easeOutCubic(uBeat)) * (nv.z < 0.0 ? 1.0 : 0.4) * mix(1.0, 0.5, uSilence);
    vA = sA;
    vB = sB;
    vC = sC;
    vBary = vec3(gl_VertexID == 0, gl_VertexID == 1, gl_VertexID == 2);
}
