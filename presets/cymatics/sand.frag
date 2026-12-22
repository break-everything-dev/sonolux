// Cymatics sand: each grain is thrown about in proportion to how much the
// plate moves under it and is drawn towards the nearest nodal line. Kicks
// throw the sand up and out as their ring wave passes; snares rattle all of
// it at once; each note taps the plate where its pitch sits, and the grains
// there hop and settle back; a riser shakes loose sand at the edges.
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

    // Bouncing: random hop scaled by local plate motion. A riser makes even
    // the grains on the lines tremble, and shakes the sand near the rim
    // loose more and more.
    float rim = smoothstep(0.72, 0.98, max(abs(g.x), abs(g.y)));
    vec2 r = hash22(vec2(float(i) + 0.5, uFrame)) * 2.0 - 1.0;
    float hop = (motion + 0.03 + 0.05 * riser + 0.4 * riser * rim) * drive;
    vec2 p = g.xy + r * hop * 2.8 * dt;

    // Notes: a quick tap where the note's pitch sits; the grains there hop
    // in place for a frame or two, whatever the plate does under them.
    vec2 sp0 = g.xy * cymPlate();
    float tap = cymTap(sp0, 0.05) * alive;
    float tapSettle = cymTap(sp0, 0.15) * alive;
    vec2 rn = hash22(vec2(float(i) * 0.43, uFrame + 47.0)) * 2.0 - 1.0;
    p += rn * min(tap, 1.0) * 0.9 * dt;

    // Settling: a damped step straight towards psi = 0 along the slope
    // (capped where the plate is flat), firmer for a moment where a note
    // tapped, so the figure is clean again before the next note. Grains also
    // wander a little along the lines, which keeps the lines filled.
    float g2 = dot(s.yz, s.yz);
    vec2 toNode = g2 > 1e-4 ? s.x * s.yz / g2 : vec2(0.0);
    float tl = length(toNode);
    toNode *= tl > 0.08 ? 0.08 / tl : 1.0;
    p -= toNode * (1.0 - exp(-dt * (1.2 + 2.5 * drive + 12.0 * min(tapSettle, 1.0))));
    vec2 along = g2 > 1e-4 ? vec2(-s.z, s.y) * inversesqrt(g2) : vec2(0.0);
    float rt = hash12(vec2(float(i) * 0.29, uFrame + 31.0)) * 2.0 - 1.0;
    p += along * rt * 0.06 * dt;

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
