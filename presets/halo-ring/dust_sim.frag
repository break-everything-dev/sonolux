// Dust simulation, one texel per particle: (radius in ring radii, angle,
// radial speed, glow). Particles orbit at their own speed (inner ones
// faster), pulled back to their home radius by a soft spring; each beat
// pushes them outwards (the push integrates the decaying uBeat, so every
// beat gives the same kick at any frame rate) and makes them glow.

void main() {
    ivec2 c = ivec2(gl_FragCoord.xy);
    float id = float(c.y * 32 + c.x);
    vec4 s = texelFetch(dust_state, c, 0);
    vec3 h = hash33(vec3(id, 7.0, uSeed * 100.0));
    // Home radius: most particles hug the outside of the ring, a few drift
    // far out, a few sit inside.
    float home = h.x < 0.85 ? 1.08 + 0.75 * h.y * h.y : 0.55 + 0.35 * h.y;
    if (s.x <= 0.0 || uFrame < 0.5) {
        fragColor = vec4(home, h.z * TAU, 0.0, 0.0);
        return;
    }
    float dt = clamp(uDelta, 0.0, 0.1);
    float pace = 0.25 + 1.4 * uEnergy;
    float omega = (0.12 + 0.25 * h.z) / pow(max(s.x, 0.3), 1.5) * pace * (0.4 + p_spin);
    float ang = mod(s.y + omega * dt, TAU);

    float vr = s.z;
    vr += (home - s.x) * 6.0 * dt;          // spring home
    vr -= vr * 2.8 * dt;                    // damping
    vr += uBeat * (1.5 + 3.0 * h.x) * dt * (0.4 + 0.6 * uBass) * (1.0 - uSilence);
    float rad = max(s.x + vr * dt, 0.2);

    float glow = s.w * exp(-dt * 3.0) + uBeat * dt * 6.0;
    fragColor = vec4(rad, ang, vr, min(glow, 1.5));
}
