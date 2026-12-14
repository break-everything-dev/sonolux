// Warp Bloom, spark spawner. Each texel is one spark: (birth time, emitter
// x, emitter y, seed). A dead spark may be reborn this frame: onsets fire
// sprays (many sparks from one emitter at once), loud music keeps a light
// trickle going, and silence lets them all burn out.
#include "warp.glsl"

void main() {
    ivec2 cell = ivec2(gl_FragCoord.xy);
    vec4 s = texelFetch(sparks, cell, 0);
    float age = uTime - s.r;
    bool dead = s.a <= 0.0 || age > sparkLife(s.a) || age < 0.0;
    if (dead) {
        float alive = 1.0 - uSilence;
        float burst = smoothstep(0.2, 0.75, uOnset) * 0.05;
        float trickle = 0.0015 + 0.006 * uEnergy;
        float prob = (burst + trickle) * p_sparks * alive * frameScale();
        float id = float(cell.y * SPARKS_W + cell.x);
        float roll = hash12(vec2(id, uFrame + 0.5));
        if (roll < prob) {
            // One emitter per third of a second, so a spray's sparks share
            // an origin. Emitters roam the middle of the screen.
            float window = floor(uTime * 3.0);
            vec2 e = (hash22(vec2(window, 3.1)) * 2.0 - 1.0) * vec2(0.8 * uAspect, 0.55);
            float seed = 0.001 + 0.998 * hash12(vec2(id + 0.25, uFrame));
            s = vec4(uTime, e, seed);
        }
    }
    fragColor = s;
}
