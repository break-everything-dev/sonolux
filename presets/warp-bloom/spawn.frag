// Warp Bloom, spark spawner. Each spark is two texels: its state in rows
// 0-31 (birth time, emitter x, emitter y, kind + seed) and its motion in
// rows 32-63 (velocity x, velocity y, lifetime, palette position). Both
// texels read the same spark and make the same choice from the same
// hashes. A dead spark may be reborn by the music:
// * a kick blows a white-gold ring out of its bloom;
// * a snare throws a bright cyan bar across the middle that swings round
//   the way it twists;
// * a hi-hat glitters on the lines in a few white glints;
// * a note rings a ring of its pitch's colour where it pinches them;
// * a riser draws sparks in from the edges, more as it builds and the
//   longer it goes on;
// * the drop bursts a big mixed spray, and the sparks the riser drew in
//   fly back out.
#include "warp.glsl"
#include "music.glsl"

void main() {
    ivec2 cell = ivec2(gl_FragCoord.xy);
    bool motionRow = cell.y >= SPARK_ROWS;
    ivec2 sc = ivec2(cell.x, motionRow ? cell.y - SPARK_ROWS : cell.y);
    vec4 s = texelFetch(sparks, sc, 0);
    vec4 m = texelFetch(sparks, sc + ivec2(0, SPARK_ROWS), 0);
    float age = uTime - s.r;
    bool dead = s.a <= 0.0 || age > m.z || age < 0.0;
    float id = float(sc.y * SPARKS_W + sc.x);
    float aspect = outAspect();

    vec4 kick = musicAt(T_KICK);
    vec4 snare = musicAt(T_SNARE);
    vec4 hat = musicAt(T_HAT);
    vec4 note = musicAt(T_NOTE);
    vec4 rs = musicAt(T_RISER);
    float angle = lineAngle();
    float alive = 1.0 - uSilence;
    float wind = riserWind(rs) * alive;
    float open = dropOpen(rs);
    bool dropNow = rs.g == 0.0 && rs.b > 0.0 && uFrame > 0.5;

    // Random numbers for this spark on this frame.
    vec3 h = hash33(vec3(id, uFrame, 3.7));
    vec3 g = hash33(vec3(id + 0.5, uFrame, 9.1));
    float seed = 0.001 + 0.998 * g.z;

    if (!dead && dropNow && floor(s.a) == K_RISER) {
        // The drop: what the riser drew in flies back out.
        vec2 pos = sparkPos(s, m, age);
        vec2 outward = pos / max(length(pos), 0.05);
        s = vec4(uTime, pos, K_DROP + fract(s.a));
        m = vec4(outward * (1.4 + 1.2 * h.y), 0.9 + 0.7 * h.z, g.x < 0.4 ? 0.5 : 0.85 + 0.15 * g.y);
    } else if (dead) {
        float scale = p_sparks * alive;
        float pDrop = dropNow ? 0.3 : 0.0;
        float pKick = hitNow(kick) ? (0.08 + 0.06 * kick.b) * (1.0 + 0.5 * open) : 0.0;
        float pSnare = hitNow(snare) ? 0.12 + 0.05 * snare.b : 0.0;
        float pHat = hitNow(hat) ? 0.02 : 0.0;
        float pNote = hitNow(note) ? 0.07 : 0.0;
        float pRiser = 0.006 * wind * (1.0 + 2.0 * riserRush(rs)) * frameScale();
        float roll = h.x / max(scale, 1e-4);
        float c1 = pDrop;
        float c2 = c1 + pKick;
        float c3 = c2 + pSnare;
        float c4 = c3 + pHat;
        float c5 = c4 + pNote;
        float c6 = c5 + pRiser;
        float ang = h.y * TAU;
        vec2 dir = vec2(cos(ang), sin(ang));
        if (roll < c1) {
            // The drop's burst: a fast ring from the kick's bloom.
            s = vec4(uTime, bloomCentre(kick.a) + dir * 0.04 * g.x, K_DROP + seed);
            m = vec4(dir * (3.0 + 2.0 * h.z), 1.0 + 0.8 * g.y, g.x < 0.4 ? 0.47 + 0.06 * g.y : 0.85 + 0.15 * g.y);
        } else if (roll < c2) {
            // Kick: an even ring blown out of the bloom, so it reads as one
            // shape; louder kicks throw it further.
            float speed = (3.0 + 0.6 * h.z) * (0.7 + 0.4 * kick.b) * (1.0 + 0.25 * open);
            s = vec4(uTime, bloomCentre(kick.a) + dir * 0.03 * g.x, K_KICK + seed);
            m = vec4(dir * speed, 0.7 + 0.4 * g.y, 0.84 + 0.16 * g.x);
        } else if (roll < c3) {
            // Snare: a bar of sparks across the middle that swings round
            // the way the field twists (its ends fastest) and spreads a
            // little outward.
            float barAngle = hash11(snare.a * 3.1 + 0.2) * PI;
            vec2 along = vec2(cos(barAngle), sin(barAngle));
            float u = g.x * 2.0 - 1.0;
            vec2 e = along * u * 0.9 + vec2(-along.y, along.x) * (h.z - 0.5) * 0.07;
            vec2 swing = snareDir(snare) * vec2(-along.y, along.x) * u * (1.4 + 0.4 * g.y);
            s = vec4(uTime, e, K_SNARE + seed);
            m = vec4((swing + along * u * 0.25) * (0.6 + 0.4 * snare.b) + 0.08 * dir, 0.45 + 0.3 * h.y, 0.47 + 0.06 * h.z);
        } else if (roll < c4) {
            // Hi-hat: a glint somewhere on one of the lines.
            float side = g.x < 0.5 ? 1.0 : -1.0;
            float x = 0.15 + 0.7 * g.y;
            vec2 e = fromLines(vec2(lineQx(x), lineWave(x, side > 0.0)), angle);
            s = vec4(uTime, e, K_HAT + seed);
            m = vec4(dir * (0.08 + 0.2 * h.z), 0.16 + 0.14 * g.x, side > 0.0 ? 0.5 : 0.85);
        } else if (roll < c5) {
            // Note: a small ring where it pinches the lines, in its colour.
            vec2 e = fromLines(vec2(lineQx(keyX(uNotePitch)), 0.0), angle);
            s = vec4(uTime, e, K_NOTE + seed);
            m = vec4(dir * (1.5 + 0.2 * h.z), 0.35 + 0.15 * g.y, noteHue(uNotePitch));
        } else if (roll < c6) {
            // Riser: from the edges, spiralling in towards the middle,
            // faster and shorter-lived the longer it builds (so the stream
            // keeps quickening instead of filling up the spark pool).
            float rush = riserRush(rs);
            vec2 e = dir * vec2(1.05 * aspect, 1.05);
            vec2 inward = -e * (0.8 + 0.2 * h.z);
            vec2 swirl = 0.35 * vec2(-e.y, e.x);
            s = vec4(uTime, e, K_RISER + seed);
            m = vec4((inward + swirl) * 1.2 * (1.0 + 0.8 * rush), (1.0 + 0.4 * g.y) * (1.0 - 0.35 * rush), 0.47 + 0.08 * g.x);
        }
    }
    fragColor = motionRow ? m : s;
}
