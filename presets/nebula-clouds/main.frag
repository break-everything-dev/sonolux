// Nebula Clouds composite: a deep star field streaming past (behind the gas,
// dimmed by its transmittance), the tone-mapped gas light, and the embedded
// stars as crisp points with telescope-style diffraction spikes.
#include "nebula.glsl"

// Four-point diffraction spikes plus a soft core; d in pixels.
float starShape(vec2 d, float r, float spike) {
    float core = exp(-dot(d, d) / (r * r));
    vec2 a = abs(d);
    float w = 0.55 * r;
    float sx = exp(-a.y / w) * max(0.0, 1.0 - a.x / spike);
    float sy = exp(-a.x / w) * max(0.0, 1.0 - a.y / spike);
    return core + 0.6 * (sx * sx + sy * sy);
}

// One zooming layer of the background star field. f = 0..1 is the layer's
// life: it starts small and dense near the centre and expands past the
// viewer, so together the layers read as forward flight.
vec3 starLayer(vec2 s, float f, float seed, float px) {
    float scale = 36.0 * exp2(-4.0 * f);
    vec2 p = s * scale + seed * 13.7;
    vec2 c = floor(p);
    if (hash12(c + seed) > 0.4) {
        return vec3(0.0);
    }
    vec2 pos = c + 0.3 + 0.4 * hash22(c + seed + 3.1);
    float pxPerUnit = 0.5 * uResolution.y / scale;
    vec2 d = (p - pos) * pxPerUnit;
    float b = pow(hash12(c + seed + 7.7), 5.0);
    float r = (0.6 + 1.2 * b * f) * px + 0.4;
    float spike = b > 0.45 ? min((5.0 + 14.0 * b) * px, 0.28 * pxPerUnit) : 0.0;
    float shape = spike > 0.0 ? starShape(d, r, spike) : exp(-dot(d, d) / (r * r));
    float life = smoothstep(0.0, 0.25, f) * (1.0 - smoothstep(0.75, 1.0, f));
    float tw = 1.0 + uTreble * 0.7 * sin(uTime * (3.0 + 6.0 * b) + c.x * 1.7 + c.y);
    // Mostly blue-white, some gold, as in deep-field images.
    vec3 tint = mix(mix(palette(0.62), vec3(1.0), 0.6), mix(palette(0.86), vec3(1.0), 0.4),
                    step(0.7, hash12(c + seed + 1.3)));
    return tint * shape * (0.3 + 1.4 * b) * life * tw;
}

void main() {
    vec2 uv = gl_FragCoord.xy / uResolution;
    vec2 s = (uv * 2.0 - 1.0) * vec2(uAspect, 1.0);
    float px = uResolution.y / 540.0;
    // Small tent blur over the low-resolution gas hides ray-march grain.
    vec2 gt = 0.5 / vec2(textureSize(gas, 0));
    vec4 g = 0.25 * (texture(gas, uv + vec2(gt.x, gt.y)) + texture(gas, uv + vec2(-gt.x, gt.y)) +
                     texture(gas, uv + vec2(gt.x, -gt.y)) + texture(gas, uv - gt));

    // Background: near-black sky and a star field that streams outwards.
    float z = nebTravel() * 0.06;
    vec3 stars = vec3(0.0);
    for (int i = 0; i < 3; i++) {
        float f = fract(z + float(i) / 3.0);
        float seed = floor(z + float(i) / 3.0) * 3.0 + float(i);
        stars += starLayer(s, f, fract(seed * 0.1373) * 50.0, px);
    }
    vec3 bg = palette(0.0) * 0.4 + stars;

    // Tone-map the gas so lit regions keep their colour instead of clipping:
    // hue-preserving (scaled by the brightest channel), with a touch of
    // per-channel roll-off so the hottest gas warms towards white.
    vec3 gc = max(g.rgb, 0.0);
    float gm = max(max(gc.r, gc.g), gc.b);
    vec3 hueKeep = gc * ((1.0 - exp(-gm * 1.5)) / max(gm, 1e-4));
    vec3 gasCol = mix(hueKeep, 1.0 - exp(-gc * 1.5), 0.1);
    vec3 col = bg * g.a + gasCol;

    // Embedded stars, projected from 3D: the lights of the glowing regions.
    vec3 ro = nebCamPos();
    vec2 ang = nebCamAngles();
    vec4 env = nebEnvelopes();
    float c0 = floor(ro.z / NEB_CELL);
    float glow = 0.45 + 0.55 * uBass + 0.25 * uEnergy;
    for (int j = 0; j < 4; j++) {
        float cj = c0 + float(j);
        vec4 st = nebStar(cj);
        vec3 v = st.xyz - ro;
        v.xz = rot(-ang.x) * v.xz;
        v.yz = rot(-ang.y) * v.yz;
        if (v.z < 0.4) {
            continue;
        }
        vec2 sp = v.xy / (v.z * 0.75);
        vec2 d = (s - sp) * 0.5 * uResolution.y;
        float near = 1.0 / v.z;
        float vis = smoothstep(0.4, 1.2, v.z) * (1.0 - smoothstep(9.0, 16.0, v.z));
        float bright = (st.w * glow + 1.4 * nebFlash(env, cj) * p_flashes) * vis * mix(0.35, 1.0, g.a);
        float r = (0.8 + 2.5 * near) * px + 0.4;
        float shape = starShape(d, r, (10.0 + 40.0 * near) * px);
        col += mix(palette(0.86), vec3(1.0), 0.55) * shape * bright * 0.8 * mix(1.0, 0.5, uSilence);
    }
    fragColor = vec4(col, 1.0);
}
