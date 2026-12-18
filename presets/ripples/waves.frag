// Ripples, one step of the damped 2D wave equation (run twice per frame):
//   h' = (2 h - h_prev + c * lap(h)) * damping
// with c = 0.32 (stable below 0.5) and a 5-point Laplacian. The edges
// absorb waves (extra damping near the border) so the pool feels open.
// Forces: a stone on each beat, raindrops on treble onsets, and a breeze
// of fine random pressure that grows with the music's energy.
#include "ripples.glsl"

float hAt(ivec2 c, ivec2 size) {
    return texelFetch(surface, clamp(c, ivec2(0), size - 1), 0).r;
}

void main() {
    ivec2 size = ivec2(uResolution);
    ivec2 c = ivec2(gl_FragCoord.xy);
    vec2 uv = gl_FragCoord.xy / uResolution;
    vec4 s = texelFetch(surface, c, 0);
    if (uFrame < 0.5) {
        s = vec4(0.0);
    }
    float h = s.r;
    float hl = hAt(c - ivec2(1, 0), size);
    float hr = hAt(c + ivec2(1, 0), size);
    float hd = hAt(c - ivec2(0, 1), size);
    float hu = hAt(c + ivec2(0, 1), size);
    float lap = hl + hr + hd + hu - 4.0 * h;

    vec2 edge = min(uv, 1.0 - uv) * vec2(GRID_ASPECT, 1.0);
    float border = smoothstep(0.0, 0.08, min(edge.x, edge.y));
    float damping = mix(0.95, mix(0.9955, 0.990, uSilence), border);
    float hn = (2.0 * h - s.g + 0.32 * lap) * damping;

    float alive = 1.0 - uSilence;
    float px = 1.0 / uResolution.y;
    vec2 aspect = vec2(GRID_ASPECT, 1.0);

    // Stone: pressed in over the beat pulse, so its ring is born eased.
    vec2 d = (uv - dropPos(uBeatCount)) * aspect;
    float r = (4.0 + 4.0 * uBass) * px * p_drops;
    hn -= exp(-dot(d, d) / (r * r)) * uBeat * 0.35 * p_drops * alive;

    // Raindrops: a few candidate positions per frame, each falling with a
    // chance that grows with treble onsets, gathered on the treble's side.
    float chance = (0.04 + 0.5 * uOnset) * smoothstep(0.03, 0.3, uTreble) * p_rain * alive;
    float trebleSide = clamp(1.5 * balanceAt(0.85), -1.0, 1.0);
    for (int i = 0; i < 4; i++) {
        vec3 hsh = hash33(vec3(uFrame, float(i), uSeed * 17.0));
        if (hsh.z < chance) {
            vec2 dr = (uv - vec2(followSound(hsh.x, trebleSide), hsh.y)) * aspect;
            hn -= exp(-dot(dr, dr) / (4.0 * px * px)) * 0.15;
        }
    }

    // Breeze: fine drifting pressure noise.
    float wind = 0.0008 * uEnergy * p_wind * alive;
    hn += noise(vec3(uv * aspect * 8.0 + vec2(0.4 * uTime, 0.1 * uTime), uTime * 1.5)) * wind;

    hn = clamp(hn, -4.0, 4.0);
    vec2 slope = 0.5 * vec2(hr - hl, hu - hd);
    fragColor = vec4(hn, h, slope);
}
