// Field lines particles: each one is a short line from where it was last
// frame to where it is now, so fast particles draw continuous silk, a
// kick's puff draws a scatter of streaks and a snare's flip draws arcs.
#include "field.glsl"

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
    int band = i % MAG_POLES;
    vec3 pole = magPole(band, T);
    vec3 m = magAxis(band, T);
    vec4 motion = magMusic(FL_POLE + band);
    float wind = magWind();
    vec4 hat = magMusic(FL_HAT);
    float glint = magHatPick(i, hat) * magEnv(hat, 0.09);
    float note = magEnv(magMusic(FL_BELL + band), 0.16);
    float spark = magSparkPick(i, wind);
    vec3 rel = p.xyz - pole;

    // Where it was last frame: undo this frame's tumble and puff, then the
    // flow step. Hats and notes draw a longer tail along the loop, so the
    // loop lights up.
    vec3 flow = v.xyz * magStep() * (1.0 + 3.0 * glint + 1.5 * note);
    vec3 tail = pole + magTurn(rel, magTumbleAxis(band), -motion.a) / clamp(motion.g, 0.5, 2.0) - flow;
    // The cage's own move (a puff or a flip) makes the streak longer than
    // the flow alone: spread the same light over it (down to a third), so
    // a hit scatters the cage without washing out its colours.
    float thin = clamp(length(flow) / max(length(p.xyz - tail), 1e-5), 0.35, 1.0);

    vec3 q = p.xyz;
    if (gl_VertexID == 0) {
        // A riser's spark is a dash flung outwards from the pole.
        q = spark > 0.5 ? q + normalize(rel + 1e-4) * (0.05 + 0.12 * wind) : tail;
    }
    vec3 s = magProject(q, T);
    gl_Position = vec4(s.xy, 0.0, 1.0);

    float speed = length(v.xyz);
    float h = hash11(float(i) * 0.73);
    // Colour by band, shifted along the loop (north/south halves differ);
    // after a riser's drop every cage runs a step warmer for a while.
    float lat = dot(m, rel) / max(length(rel), 1e-4);
    float t = 0.3 + 0.62 * (float(band) + h * 0.6) / float(MAG_POLES) + 0.07 * lat;
    t = min(t + 0.11 * magOpen(), 0.98);
    vec3 col = palette(t);
    col = mix(col, vec3(1.0), smoothstep(1.0, 3.0, speed) * 0.5);
    // A note burns its pole's loops white-hot; hats and sparks glint white.
    col = mix(col, vec3(1.0), max(max(0.45 * note, 0.5 * glint), 0.6 * spark));
    // Fade in after respawn and out at the end of life; nearer = brighter.
    float life = smoothstep(0.0, 0.15, p.w) * smoothstep(1.4, 1.1, p.w);
    float depthK = clamp(3.5 / s.z, 0.6, 1.6);
    // Slow particles and the crowded dipole core would pile up light: dim them.
    float core = smoothstep(0.02, 0.1, length(rel));
    float k = 0.028 * max(smoothstep(0.05, 0.6, speed), spark) * core * life * depthK;
    // A riser's faster swirl draws longer streaks: dim them a little, so
    // the knot glows without washing out.
    k *= spark > 0.5 ? 1.0 : thin / (1.0 + wind);
    k *= 24576.0 / float(max(uInstanceCount, 1024)) * 0.7 + 0.3;
    // The music: a kick brightens the bass pole's cage (the others a
    // little), a note its pole's loops, hats their glints, a riser its
    // sparks.
    float kick = magEnv(magMusic(FL_KICK), 0.12) * (band == 0 ? 0.5 : 0.15);
    // Notes burn brighter as a riser builds, so they stay clear on the knot.
    float lift = 1.0 + kick + (2.0 + 1.5 * wind) * note + 2.0 * glint + 2.0 * spark;
    vColor = col * k * (0.8 + 0.5 * magBand(band)) * lift;
}
