// Field-lines position step and respawning (life in w; negative = just
// respawned, so the renderer skips one streak). The music moves each cage
// as a whole round its pole: the kick's puff scales it out and back, the
// snare's whip turns it round its axis, a riser tumbles it (along with its
// axis). All keep every particle on its loop, so the cages stay crisp.
#include "field.glsl"

void main() {
    int i = magIndex(gl_FragCoord.xy);
    vec4 p = texelFetch(pos, ivec2(gl_FragCoord.xy), 0);
    if (i >= p_count) {
        fragColor = p;
        return;
    }
    vec4 v = texelFetch(vel, ivec2(gl_FragCoord.xy), 0);
    float dt = magStep();
    float T = magTime();
    int k = i % MAG_POLES;
    vec3 np = p.xyz + v.xyz * dt;
    vec4 motion = magMusic(FL_POLE + k);
    vec3 pole = magPole(k, T);
    vec3 rel = magTurn(np - pole, magAxis(k, T), motion.b) * clamp(motion.g, 0.5, 2.0);
    np = pole + magTurn(rel, magTumbleAxis(k), motion.a);
    float life = abs(p.w) - dt * 0.1;
    if (life <= 0.0 || dot(np, np) > 9.0) {
        // Respawn on a random point of its own field line.
        vec3 h = hash33(vec3(float(i), uFrame, 7.0));
        float L = (0.25 + 0.55 * hash11(float(i) * 0.917 + 2.0)) * magShell(k);
        vec3 m = magAxis(k, T);
        vec3 e1 = normalize(cross(m, abs(m.y) < 0.9 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)));
        vec3 e2 = cross(m, e1);
        float th = mix(0.5, PI - 0.5, h.x);
        float ph = h.y * TAU;
        vec3 n = sin(th) * (cos(ph) * e1 + sin(ph) * e2) + cos(th) * m;
        np = pole + n * L * sin(th) * sin(th);
        fragColor = vec4(np, -(0.4 + h.z));
        return;
    }
    fragColor = vec4(np, life);
}
