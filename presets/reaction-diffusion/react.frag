// Reaction Diffusion, one Gray-Scott step (run STEPS times per frame).
//   dA/dt = DA lap(A) - A B^2 + f (1 - A)
//   dB/dt = DB lap(B) + A B^2 - (k + f) B
// with DA = 1, DB = 0.5 and a 3x3 Laplacian (centre -1, sides 0.2,
// corners 0.05). The feed/kill pair moves along a path through the
// classic regimes: dividing spots (mitosis) -> worms -> branching coral.
// Bass pushes towards coral, quiet passages towards spots; a slow noise
// field varies it across the screen, and a drifting "tide" thins out one
// region at a time so the reef keeps renewing itself. Beats plant seeds.
#include "rd.glsl"

vec4 cell(ivec2 c, ivec2 size) {
    return texelFetch(rd, (c + size) % size, 0);
}

void main() {
    ivec2 size = ivec2(uResolution);
    ivec2 c = ivec2(gl_FragCoord.xy);
    vec2 uv = gl_FragCoord.xy / uResolution;
    vec4 s = cell(c, size);
    // A fresh (all-zero) buffer starts as the empty medium: A = 1, B = 0.
    if (uFrame < 0.5) {
        s = vec4(1.0, 0.0, 0.0, 0.0);
    }

    vec2 lap = -s.rg
        + 0.2 * (cell(c + ivec2(1, 0), size).rg + cell(c - ivec2(1, 0), size).rg
            + cell(c + ivec2(0, 1), size).rg + cell(c - ivec2(0, 1), size).rg)
        + 0.05 * (cell(c + ivec2(1, 1), size).rg + cell(c - ivec2(1, 1), size).rg
            + cell(c + ivec2(1, -1), size).rg + cell(c - ivec2(1, -1), size).rg);
    if (uFrame < 0.5) {
        lap = vec2(0.0);
    }

    // Growth regime along the spots -> worms -> coral path, from the music:
    // loud, bassy passages grow coral, quiet ones let it break up into
    // dividing spots. The chemistry itself smooths the beat-to-beat jitter.
    float t = uMusicTime;
    float drive = smoothstep(0.15, 0.75, 0.6 * uBass + 0.6 * uEnergy);
    float regime = 0.1 + 0.85 * drive;
    // Variety across the screen. The grid wraps around (a torus), so this
    // field uses whole-number frequencies to wrap with it: any seam in f/k
    // would act as a wall that the worms line up against.
    float ph = uSeed * TAU;
    float vf = 0.6 * sin(TAU * (2.0 * uv.x + uv.y) + 0.05 * t + ph) * cos(TAU * uv.y - 0.04 * t)
        + 0.4 * sin(TAU * (3.0 * uv.x - 2.0 * uv.y) - 0.03 * t + 2.0 * ph);
    regime += p_variety * 0.3 * vf;
    regime = clamp(regime, 0.0, 1.0);
    float f = mix(0.0367, 0.0545, regime);
    float k = mix(0.0649, 0.0620, regime);
    // Near silence the kill rate rises until the reef dissolves into a few
    // drifting spots, ready to regrow when the music returns.
    // (Not in the first seconds, so the opening seeds survive a quiet start.)
    k += 0.0045 * max(uSilence, (1.0 - smoothstep(0.0, 0.05, uEnergy)) * smoothstep(3.0, 6.0, uTime));

    // The tide: a soft region drifting across the grid where the kill rate
    // is raised, slowly dissolving the reef there so it can regrow.
    vec2 tide = vec2(0.5 + 0.5 * sin(0.021 * t + 1.0), 0.5 + 0.5 * sin(0.017 * t + 2.0));
    vec2 dtide = uv - tide;
    dtide = (dtide - floor(dtide + 0.5)) * vec2(GRID_ASPECT, 1.0);
    k += 0.005 * exp(-dot(dtide, dtide) * 8.0);

    // Quiet music slows the reaction; silence nearly freezes it.
    float dt = p_growth * mix(1.0, 0.15, uSilence) * (0.55 + 0.45 * smoothstep(0.0, 0.3, uEnergy));

    float A = s.r;
    float B = s.g;
    float abb = A * B * B;
    A += (1.0 * lap.r - abb + f * (1.0 - A)) * dt;
    B += (0.5 * lap.g + abb - (k + f) * B) * dt;

    // Seeds: the current beat's seed, a slow drip of seeds so the quiet
    // intro grows too, and a handful on the very first frame.
    float px = 1.0 / uResolution.y;
    vec2 sp = seedPos(uBeatCount);
    vec2 d = (uv - sp) * vec2(GRID_ASPECT, 1.0);
    float r = (4.0 + 3.0 * uBass) * px;
    float disc = smoothstep(r, r * 0.6, length(d));
    B += disc * 0.5 * uBeat * p_seeding * (1.0 - uSilence) / STEPS;

    float drip = floor(uTime / 2.5);
    vec2 dd = (uv - seedPos(drip + 1000.0)) * vec2(GRID_ASPECT, 1.0);
    B += smoothstep(5.0 * px, 3.0 * px, length(dd)) * step(fract(uTime / 2.5), 0.05) * 0.1 / STEPS;
    if (uFrame < 2.5) {
        for (int i = 0; i < 6; i++) {
            vec2 di = (uv - seedPos(500.0 + float(i))) * vec2(GRID_ASPECT, 1.0);
            B += smoothstep(8.0 * px, 5.0 * px, length(di)) * 0.3;
        }
    }

    A = clamp(A, 0.0, 1.0);
    B = clamp(B, 0.0, 1.0);
    // Slow follower of B: where B is ahead of it, growth is fresh.
    float follow = s.b + (B - s.b) * (0.0012 * p_growth);
    fragColor = vec4(A, B, clamp(follow, 0.0, 1.0), 1.0);
}
