// Cymatics sand: each grain is thrown about in proportion to how much the
// plate moves under it and is drawn towards the nearest nodal line, firmly
// for a moment after each note, so a key re-forms the figure. Kicks throw the
// sand up and out as their ring wave passes; snares rattle all of it at once.
#include "cymatics.glsl"

void main() {
    ivec2 tc = ivec2(gl_FragCoord.xy);
    int i = tc.y * 256 + tc.x;
    vec4 g = texelFetch(sand, tc, 0);
    if (i >= p_grains) {
        fragColor = g;
        return;
    }
    if (uFrame < 0.5 || g.w < 0.5) {
        // Sprinkle evenly over the plate.
        vec2 h = hash22(vec2(float(i), 3.7 + uSeed));
        fragColor = vec4(h * 2.0 - 1.0, 0.0, 1.0);
        return;
    }
    float dt = min(uDelta, 0.05);
    float drive = cymDrive();
    float riser = cymRiser();
    float alive = 1.0 - uSilence;
    vec3 s = cymShape(g.xy);
    float motion = abs(s.x) * 0.5;   // 0 on a node, 1 on the strongest antinode

    // Bouncing: random hop scaled by local plate motion. Each note rings the
    // plate hard in its new mode, so the grains off its nodal lines leap; a
    // riser makes even the grains on the lines tremble.
    float note = cymHit(CYM_NOTE, 0.12) * alive;
    float strike = cymHit(CYM_NOTE, 0.05) * alive;
    vec2 r = hash22(vec2(float(i) + 0.5, uFrame)) * 2.0 - 1.0;
    float hop = (motion + 0.03 + 0.05 * riser) * (drive + 2.2 * strike);
    vec2 p = g.xy + r * hop * 2.8 * dt;

    // Settling: a damped step straight towards psi = 0 along the slope
    // (capped where the plate is flat), firmer for a moment after a note,
    // so the sand flows onto the new figure within a few frames. Grains also
    // wander along the lines, which keeps the lines filled instead of the
    // sand gathering where the figures of several notes cross.
    float g2 = dot(s.yz, s.yz);
    vec2 toNode = g2 > 1e-4 ? s.x * s.yz / g2 : vec2(0.0);
    float tl = length(toNode);
    toNode *= tl > 0.08 ? 0.08 / tl : 1.0;
    p -= toNode * (1.0 - exp(-dt * (1.2 + 2.5 * drive + 10.0 * note)));
    vec2 along = g2 > 1e-4 ? vec2(-s.z, s.y) * inversesqrt(g2) : vec2(0.0);
    float rt = hash12(vec2(float(i) * 0.29, uFrame + 31.0)) * 2.0 - 1.0;
    p += along * rt * (0.1 + 0.5 * note) * dt;

    // Kick: the ring wave from the centre bolt throws the grains it passes
    // up and outwards; they fall back onto the lines.
    vec2 sp = p * cymPlate();
    float front = cymKickFront(sp) * alive;
    vec2 out1 = sp / max(length(sp), 1e-3);
    vec2 rk = hash22(vec2(float(i) * 0.71, cymState(CYM_KICK).a)) * 2.0 - 1.0;
    p += (0.6 * out1 + 0.5 * rk) * front * (0.9 + 0.4 * cymDrop()) * dt / cymPlate();

    // Snare: the whole plate rattles; every grain jumps in place.
    float snare = cymHit(CYM_SNARE, 0.07) * alive;
    vec2 rs = hash22(vec2(float(i) * 1.37, uFrame + 17.0)) * 2.0 - 1.0;
    p += rs * snare * 1.1 * dt;

    // Keep grains on the plate (bounce off the rim).
    p = clamp(p, vec2(-0.995), vec2(0.995));
    // z: how airborne the grain is (eased), for rendering.
    float air = max(hop, max(front, snare) * 0.8);
    float z = mix(g.z, air, 1.0 - exp(-dt / 0.06));
    fragColor = vec4(p, z, 1.0);
}
