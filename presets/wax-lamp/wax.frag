// Wax-lamp wax simulation, one texel per blob: (x, y, vy, temperature).
// Wax warms near the bulb at the bottom (faster with the bass), becomes
// buoyant and rises, cools near the top and sinks again: the classic cycle.
#include "lamp.glsl"

void main() {
    int i = int(gl_FragCoord.x);
    float dt = clamp(uDelta, 0.0, 0.05);
    float alive = 1.0 - uSilence;
    if (i == ENV_TEXEL) {
        vec4 e = texelFetch(wax, ivec2(i, 0), 0);
        e.x = mix(e.x, uBass * alive, 1.0 - exp(-dt / 0.35));
        e.y = mix(e.y, uEnergy * alive, 1.0 - exp(-dt / 0.8));
        e.z = mix(e.z, clamp(0.6 * uMid + 0.4 * uHighMid, 0.0, 1.0) * alive, 1.0 - exp(-dt / 0.6));
        fragColor = e;
        return;
    }
    if (i >= p_blobs) {
        fragColor = vec4(0.0);
        return;
    }
    vec4 s = texelFetch(wax, ivec2(i, 0), 0);
    float fi = float(i);
    float y0 = waxY0();
    float y1 = waxY1();
    float r = blobRadius(i);

    // First frame (or a new blob): scatter through the vessel.
    if (s.w <= 0.0) {
        float h = hash11(fi * 3.7 + uSeed * 11.0);
        s = vec4((hash11(fi * 1.3 + 2.0) - 0.5) * 0.5 * waxW(0.0),
                 mix(y0 + r, y1 - r, h), 0.0, 0.2 + 0.6 * hash11(fi * 5.1 + 1.0));
    }

    float span = y1 - y0;
    vec4 env = texelFetch(wax, ivec2(ENV_TEXEL, 0), 0);
    float hgt = (s.y - y0) / span;            // 0 at the bottom .. 1 at the top

    // Heating at the bottom, cooling at the top and a little everywhere.
    float heatRate = p_heat * (0.05 + 0.6 * uBass * alive + 0.15 * uEnergy * alive);
    float temp = s.w;
    temp += dt * heatRate * smoothstep(0.2, 0.0, hgt) * (1.2 - temp);
    temp -= dt * (0.03 + 0.25 * smoothstep(0.7, 1.0, hgt)) * temp;
    temp = clamp(temp, 0.01, 1.0);

    // Buoyancy against drag; each blob has its own balance point.
    float bal = 0.45 + 0.1 * hash11(fi * 9.2);
    float acc = (temp - bal) * 0.5 - s.z * 1.6;
    float vy = s.z + acc * dt;
    // A gentle squeeze on beats.
    vy += uBeat * uBeat * 0.02 * dt * sign(temp - bal);
    // Loud passages make the wax travel faster (bass most of all).
    float pace = 0.75 + 0.6 * env.x + 0.5 * env.y;
    float y = s.y + vy * dt * span * pace;
    if (y < y0 + r * 0.6) {
        y = y0 + r * 0.6;
        vy = max(vy, 0.0);
    }
    if (y > y1 - r) {
        y = y1 - r;
        vy = min(vy, 0.0);
    }

    // Lazy sideways drift, kept inside the glass.
    float T = uMusicTime * 0.25;
    float target = (p_vessel ? 0.8 : 0.55) * waxW(y) * sin(T * (0.6 + 0.3 * hash11(fi)) + fi * 1.7);
    float x = s.x + (target - s.x) * (1.0 - exp(-dt * 0.4));
    float lim = max(waxW(y) - r * 0.8, 0.0);
    x = clamp(x, -lim, lim);

    fragColor = vec4(x, y, vy, temp);
}
