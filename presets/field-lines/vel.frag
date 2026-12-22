// Field-lines velocity step. Each particle's velocity relaxes towards the
// flow along its own dipole's field line (plus a drift round the axis and a
// pull back onto its shell), lightly deflected by the other dipoles. The
// drums move the cages in the position pass (puff and twist), which keeps
// the loops intact; here a riser makes the loops race a little, and the
// drop's first kick blows the riser's knot apart.
#include "field.glsl"

void main() {
    int i = magIndex(gl_FragCoord.xy);
    vec4 v = texelFetch(vel, ivec2(gl_FragCoord.xy), 0);
    vec4 p = texelFetch(pos, ivec2(gl_FragCoord.xy), 0);
    if (i >= p_count) {
        fragColor = v;
        return;
    }
    if (p.w <= 0.0) {
        // Respawned by the position pass last frame: start at rest.
        fragColor = vec4(0.0, 0.0, 0.0, v.w);
        return;
    }
    float dt = magStep();
    float T = magTime();
    int k = i % MAG_POLES;
    float hk = hash11(float(i) * 1.31 + 0.5);
    float dir = hk < 0.5 ? 1.0 : -1.0;          // direction of travel along the loop
    float L = (0.25 + 0.55 * hash11(float(i) * 0.917 + 2.0)) * magShell(k);

    vec3 m = magAxis(k, T);
    vec3 d = p.xyz - magPole(k, T);
    float r = max(length(d), 1e-4);
    vec3 n = d / r;
    float c = dot(m, n);
    float sin2 = max(1.0 - c * c, 0.04);
    float s = magStrength(k);

    // Dipole field direction (3 (m.n) n - m), unit length.
    vec3 B = 3.0 * c * n - m;
    float bl = length(B);
    B = bl > 1e-4 ? B / bl : m;
    vec3 u = B * dir * (0.5 + 0.6 * s) * (1.0 + 0.3 * magWind());
    // Drift round the axis (the cage spins).
    u += cross(m, n) * (0.15 + 0.45 * s) * smoothstep(0.0, 0.1, r);
    // Stay on this particle's loop: a field line is r = L sin^2(theta).
    float lCur = r / sin2;
    u -= n * clamp(lCur - L, -1.0, 1.0) * 1.6 * sin2;

    // The other dipoles deflect it a little.
    float spread = magSpread();
    for (int j = 0; j < MAG_POLES; j++) {
        if (j == k) {
            continue;
        }
        vec3 dj = p.xyz - magPoleAt(j, T, spread);
        float r2 = dot(dj, dj) + 0.04;
        u += cross(magAxis(j, T), dj) * (0.06 * magStrength(j) / r2);
    }
    // Soft containment.
    float R = length(p.xyz);
    u -= p.xyz * max(R - 1.7, 0.0) * 3.0;

    vec3 nv = mix(v.xyz, u, 1.0 - exp(-dt * 2.2));
    // The drop: the riser's knot blows apart from the middle (one impulse,
    // on the frame its first kick lands).
    if (magDropNow()) {
        float hj = 0.6 + 0.8 * hash11(float(i) * 2.17 + 0.3);
        nv += normalize(p.xyz + 1e-3) * 2.6 * magDrop(1.0) * p_burst * hj;
    }
    fragColor = vec4(nv, 0.0);
}
