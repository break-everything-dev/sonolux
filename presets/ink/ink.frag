// Ink, dye pass: carry last frame's ink (rgb) and light (a) along the
// flow, let them fade (ink settles out faster near the floor of the tank,
// thin haze clears sooner than thick ink, light fades in a fraction of a
// second), and pour in new ink and light from the music: a drop on each
// kick, a bright slash on each snare, glitter on each hi-hat, a bead on
// each note, three threads fed by the low-mid, mid and high-mid bands, and
// a riser's bubbles.
#include "ink.glsl"
#include "music.glsl"

void main() {
    float dt = simDt();
    vec2 uv = vUv;
    vec2 p = uvToP(uv);
    float alive = 1.0 - uSilence;
    float drops = clamp(p_drops, 0.0, 2.0);

    vec4 kick = musicAt(T_KICK);
    vec4 snare = musicAt(T_SNARE);
    vec4 hat = musicAt(T_HAT);
    vec4 note = musicAt(T_NOTE);
    vec4 rs = musicAt(T_RISER);
    float wind = riserWind(rs);
    float open = dropOpen(rs);

    vec2 v = texture(vel, uv).rg;
    vec4 prev = texture(dye, pToUv(p - v * dt));
    vec3 ink = prev.rgb;
    float light = prev.a;
    if (uFrame < 0.5) {
        ink = vec3(0.0);
        light = 0.0;
    }
    float halfLife = mix(3.0, 14.0, p_linger) * mix(1.0, 0.5, uSilence);
    halfLife *= mix(0.35, 1.0, smoothstep(-1.0, -0.6, p.y));
    // Thin ink clears much sooner than thick ink, so dark water stays
    // open between the plumes and new ink shows against it.
    float m = max(ink.r, max(ink.g, ink.b));
    halfLife *= mix(0.16, 1.0, smoothstep(0.08, 1.2, m));
    // The drop clears the thin ink a riser boiled up in the lower tank, so
    // the drop's burst and first hits land in fresh water.
    float clearing = rs.b * exp(-rs.g / 0.6) * (1.0 - smoothstep(-0.4, 0.2, p.y))
        * (1.0 - smoothstep(0.6, 1.5, m));
    halfLife *= mix(1.0, 0.2, clearing);
    ink *= exp2(-dt / halfLife);
    // Light fades within a fraction of a second, a little sooner just
    // after the drop, so the froth bursts up and is gone.
    light *= exp2(-dt / (rs.g < 0.4 ? 0.15 : 0.25));

    // Kick drop: a big drop at the surface, there in full on the frame of
    // the hit, then a short pour. Coloured by the band balance (bass ->
    // deep, mids -> middle, treble -> light end of the palette), with a
    // little variety per drop; after a riser in the palette's light end.
    // Dark water: bass -> palette(0.3), mids -> 0.56, treble -> 0.82 (the
    // palette's pure top end can turn olive when dim; 0.82 stays clean).
    float bandSum = max(uBass + uMid + uTreble, 1e-3);
    float jitter = 0.12 * (hash11(kick.a + 0.5) - 0.5);
    float tb = (0.12 * uBass + 0.42 * uMid + 0.68 * uTreble) / bandSum;
    tb = clamp(mix(tb, 0.6, 0.75 * open) + jitter, 0.05, 0.8);
    float tg = (0.3 * uBass + 0.56 * uMid + 0.82 * uTreble) / bandSum;
    tg = clamp(mix(tg, 0.72, 0.75 * open) + jitter, 0.25, 0.88);
    vec2 dp = p - dropPos(kick.a);
    float r = (0.06 + 0.02 * uBass + 0.025 * open + 0.03 * dropRelease(rs)) * drops;
    float disc = exp(-dot(dp, dp) / max(r * r, 1e-6));
    float kickInk = hitEnv(kick, 0.1) * 12.0 * dt;
    if (hitNow(kick)) {
        kickInk += 2.2 * kick.b * (1.0 + 0.4 * open);
        // A bright rim of light round the drop, brighter after a riser.
        light += disc * (0.5 + 1.2 * open) * kick.b * alive * min(drops, 1.0);
    }
    ink += inkDye(tg, tb) * disc * kickInk * alive * min(drops, 1.0);

    // The drop's first kick: the froth bursts upwards as a great bloom of
    // light-coloured ink and light from the floor of the tank, the biggest
    // of the song (the velocity pass blows it upwards).
    float boom = dropRelease(rs);
    if (hitNow(kick) && boom > 0.05) {
        vec2 bc = p - vec2(0.0, -0.6);
        vec2 bs = vec2(abs(p.x) - 0.6 * outAspect(), p.y + 0.7);
        float bloom = exp(-dot(bc, bc) / (0.26 * 0.26)) + 0.6 * exp(-dot(bs, bs) / (0.16 * 0.16));
        ink += inkDye(clamp(0.72 + jitter, 0.25, 0.88), 0.6) * bloom * 1.3 * boom * alive;
        light += bloom * 1.6 * boom * alive;
    }

    // Snare: a bright slash of pale ink through the whirl, which winds it
    // into an S.
    if (hitNow(snare)) {
        vec2 d = p - whirlPos(snare.a);
        float ang = hash11(snare.a + 7.5) * PI;
        vec2 dir = vec2(cos(ang), sin(ang));
        float len = 0.28 + 0.1 * open;
        float along = dot(d, dir);
        float across = dot(d, vec2(-dir.y, dir.x));
        float slash = exp(-across * across / (0.02 * 0.02)) * (1.0 - smoothstep(0.5 * len, len, abs(along)));
        light += slash * 2.2 * snare.b * alive;
        ink += inkDye(0.95, 0.75) * slash * 0.6 * snare.b * alive;
    }

    // Hi-hat: glitter on the ink, a few specks in each patch of it.
    if (hitNow(hat)) {
        vec2 gp = p / 0.05;
        vec2 cell = floor(gp);
        vec3 gh = hash33(vec3(cell, hat.a * 1.37 + uSeed * 5.0));
        vec2 f = fract(gp) - (0.3 + 0.4 * gh.xy);
        float speck = exp(-dot(f, f) / (0.16 * 0.16)) * step(gh.z, 0.07);
        light += speck * smoothstep(0.08, 0.6, m) * 2.0 * hat.b * alive;
    }

    // Note: a bead of ink at the surface where its pitch sits, in the
    // pitch's own colour (at equal brightness), with a glint on the frame
    // the key is pressed. During a riser the bead clears a dark pocket in
    // the churned ink round it and glints brighter, so the notes stay
    // clear on top of the froth.
    float pitch = musicAt(T_PITCH).r;
    vec2 np = p - notePos(pitch);
    float bead = exp(-dot(np, np) / (0.062 * 0.062));
    float noteInk = hitEnv(note, 0.08) * 6.0 * dt;
    if (hitNow(note)) {
        float gr = 0.042 * (1.0 + 0.35 * wind);
        ink *= 1.0 - 0.75 * wind * exp(-dot(np, np) / (0.12 * 0.12));
        noteInk += 1.8 * note.b;
        light += exp(-dot(np, np) / (gr * gr)) * 1.8 * (1.0 + 1.2 * wind) * note.b * alive;
    }
    float nh = noteHue(pitch);
    ink += inkDye(nh, nh * 0.85) * bead * noteInk * alive;

    // Riser: bubbles of light rise from the floor, more streams as it
    // builds.
    light += fizzAt(p, wind, 0.032) * 4.5 * alive * dt;

    // Threads.
    float bands[3] = float[3](uLowMid, uMid, uHighMid);
    for (int i = 0; i < 3; i++) {
        vec2 dq = p - threadPos(i);
        float s = exp(-dot(dq, dq) / 0.0006);
        float drift = 0.05 * sin(0.05 * uTime + float(i));
        float tc = 0.25 + 0.2 * float(i) + drift;
        float tcg = 0.3 + 0.26 * float(i) + drift;
        // A gentle base trickle while music plays, so quiet intros draw too.
        float rate = (p_paper ? 0.12 : 0.3) * smoothstep(0.02, 0.08, uEnergy) + bands[i];
        ink += inkDye(tcg, tc) * s * rate * 6.0 * p_threads * alive * dt;
    }
    fragColor = vec4(clamp(ink, 0.0, 6.0), clamp(light, 0.0, 4.0));
}
