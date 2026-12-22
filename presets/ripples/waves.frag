// Ripples, one step of the damped 2D wave equation (run twice per frame):
//   h' = (2 h - h_prev + c * lap(h)) * damping
// with c = 0.32 (stable below 0.5) and a 5-point Laplacian. The edges
// absorb waves (extra damping near the border) so the pool feels open.
// Forces, each a single impulse on the frame of the hit: a stone on each
// kick, a splash ring on each snare, a patter of raindrops on each hi-hat,
// a pebble on each note, placed left to right by pitch like keys on a
// keyboard. A hit in the drums buffer lasts one frame, so each impulse acts
// in both of that frame's steps, whatever the frame rate. Lasting noise (a
// riser) rains across the whole pool, harder as it builds, and a light
// breeze ruffles the water while music plays.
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

    vec4 kick = texelFetch(drums, ivec2(0, 0), 0);
    vec4 snare = texelFetch(drums, ivec2(1, 0), 0);
    vec4 hat = texelFetch(drums, ivec2(2, 0), 0);
    vec4 note = texelFetch(drums, ivec2(3, 0), 0);

    // Kick: one big stone, deeper for a harder kick.
    if (kick.b > 0.0) {
        vec2 d = (uv - hitPos(kick.r, 0.1, 0.0)) * aspect;
        float r = (5.0 + 3.0 * uBass) * px * p_drops;
        hn -= exp(-dot(d, d) / (r * r)) * kick.b * 0.9 * p_drops;
    }

    // Snare: a thin ring pressed in at once, so it leaves as a crisp
    // double ring, unlike the stone's broad one.
    if (snare.b > 0.0) {
        vec2 d = (uv - hitPos(snare.r, 0.4, 7.0)) * aspect;
        float rr = (length(d) - 7.0 * px * p_drops) / (1.6 * px);
        hn -= exp(-rr * rr) * snare.b * 0.5 * p_drops;
    }

    // Hi-hat: a patter of small raindrops.
    if (hat.b > 0.0) {
        int n = int(round(6.0 * p_rain));
        for (int i = 0; i < 12; i++) {
            if (i >= n) {
                break;
            }
            vec2 dr = (uv - hitPos(hat.r * 13.0 + float(i), 0.66, 19.0)) * aspect;
            hn -= exp(-dot(dr, dr) / (3.0 * px * px)) * hat.b * 0.2;
        }
    }

    // Note: a pebble where notePos puts it (by pitch).
    if (note.b > 0.0) {
        vec2 d = (uv - notePos(note.r)) * aspect;
        float r = 3.0 * px * p_drops;
        hn -= exp(-dot(d, d) / (r * r)) * note.b * 0.38 * p_drops;
    }

    // Noise rain: drops anywhere, more of them as lasting noise builds
    // (about as many per second at any frame rate).
    float chance = smoothstep(0.12, 0.9, uNoise) * 0.9 * p_rain * clamp(uDelta * 30.0, 0.0, 2.0);
    for (int i = 0; i < 4; i++) {
        vec3 hsh = hash33(vec3(uFrame, float(i), uSeed * 17.0));
        if (hsh.z < chance) {
            vec2 dr = (uv - hsh.xy) * aspect;
            hn -= exp(-dot(dr, dr) / (4.0 * px * px)) * 0.15;
        }
    }

    // Breeze: fine drifting pressure noise, kept light so the hits stand
    // out, stronger with lasting noise.
    float wind = (0.0003 + 0.0007 * uNoise) * p_wind * alive * smoothstep(0.0, 0.2, uEnergy);
    hn += noise(vec3(uv * aspect * 8.0 + vec2(0.4 * uTime, 0.1 * uTime), uTime * 1.5)) * wind;

    hn = clamp(hn, -4.0, 4.0);
    vec2 slope = 0.5 * vec2(hr - hl, hu - hd);
    fragColor = vec4(hn, h, slope);
}
