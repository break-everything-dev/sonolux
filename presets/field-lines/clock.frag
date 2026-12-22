// Field-lines clock: r = this frame's simulation step, g = simulation
// time, b = the music time it was derived from. Steps by music time (slow in calm
// passages, fast in loud ones); a riser winds it up step by step.
#include "field.glsl"

void main() {
    vec4 prev = texelFetch(clock, ivec2(0, 0), 0);
    // Simulation clock: music time, but never slower than 0.6x real time so
    // calm passages still flow (they are just lazier than loud ones), and
    // up to 3.2x real time as a riser builds, so the whole field swirls
    // faster and faster into the drop.
    float floorRate = 0.6 + 2.6 * magWind();
    float step = uFrame < 0.5 ? 0.0 : max(uMusicTime - prev.b, floorRate * min(uDelta, 0.1));
    fragColor = vec4(step, prev.g + step, uMusicTime, 1.0);
}
