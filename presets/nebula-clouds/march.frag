// Nebula Clouds ray march (reduced resolution, temporally smoothed).
//
// A deep-field look: thin ionised gas glows in the palette's cool middle,
// dense dust columns absorb and stand as dark silhouettes, and the skin of
// those columns (the ionisation front facing the embedded stars) glows in the
// palette's warm top. The bass brightens every star; beat envelopes swell one
// star's neighbourhood at a time.
#include "nebula.glsl"

// Raw gas field: fbm detail plus large-scale structure (clearings and walls).
float gasField(vec3 p, float camZ) {
    vec3 q = p * 0.6 + vec3(0.0, 0.0, uTime * 0.006);
    float n = fbm(q, 4);
    float big = noise(p * 0.07 + vec3(uSeed * 9.0, 0.0, 0.0));
    // A clear corridor along the flight path keeps the view deep instead of
    // filling the screen with the nearest fog.
    // It only reaches a few units ahead, so the far view stays full of gas.
    float corridor = (1.0 - smoothstep(0.5, 1.8, length(p.xy - nebPath(p.z)))) *
                     (1.0 - smoothstep(3.0, 7.0, p.z - camZ));
    return n + 0.3 * big + 0.1 * (p_density - 1.0) - 0.35 * corridor;
}

void main() {
    vec2 uv = gl_FragCoord.xy / uResolution;
    vec2 s = (uv * 2.0 - 1.0) * vec2(uAspect, 1.0);
    vec3 ro = nebCamPos();
    vec3 rd = nebRayDir(s);

    vec4 env = nebEnvelopes();
    float alive = mix(1.0, 0.4, uSilence);
    // Bass = weight: every star glows brighter.
    float glow = 0.35 + 0.65 * uBass + 0.25 * uEnergy;
    // Mids nudge the gas colour along the palette's cool middle.
    vec3 cool = palette(0.54 + 0.06 * uMid);
    vec3 warm = palette(0.84);

    vec3 acc = vec3(0.0);
    float T = 1.0;
    // Jittered start (changes every frame) + temporal blend = smooth gas.
    float jitter = hash12(gl_FragCoord.xy + fract(uFrame * 0.618) * 97.0);
    float t = 0.25 + 0.3 * jitter;
    int steps = clamp(p_steps, 8, 96);
    for (int i = 0; i < 96; i++) {
        if (i >= steps || T < 0.03) {
            break;
        }
        vec3 p = ro + rd * t;
        float dt = 0.25 + t * 0.06;
        float n = gasField(p, ro.z);
        float thin = smoothstep(-0.04, 0.16, n);
        if (thin > 0.002) {
            float dust = smoothstep(0.15, 0.24, n);
            float skin = smoothstep(0.09, 0.15, n) * (1.0 - dust);
            // Light from the two nearest embedded stars along z.
            float c = floor(p.z / NEB_CELL) - (fract(p.z / NEB_CELL) < 0.5 ? 1.0 : 0.0);
            float lit = 0.0;
            float hot = 0.0;
            for (int j = 0; j < 2; j++) {
                float cj = c + float(j);
                vec4 st = nebStar(cj);
                float flash = nebFlash(env, cj) * p_flashes;
                vec3 dl = p - st.xyz;
                float r2 = dot(dl, dl);
                lit += st.w * glow * exp(-r2 * 0.25) + 0.8 * flash * exp(-r2 * 0.4);
                hot += (st.w * glow * glow + 1.2 * flash) * exp(-r2 * 0.6);
            }
            // Distant gas fades into the dark so the flight has depth.
            // Gas right next to the camera fades out instead of smearing
            // across the screen.
            float fog = exp(-t * 0.06) * smoothstep(0.4, 2.5, t);
            vec3 em = cool * (0.05 + 1.4 * lit) * thin * (1.0 - 0.9 * dust) * (1.0 - 0.6 * skin) + warm * hot * skin * 4.0;
            acc += T * em * dt * fog * alive * 1.15;
            T *= exp(-(0.3 * thin + 6.0 * dust) * dt);
        }
        t += dt;
    }
    vec4 now = vec4(acc, T);
    vec4 prev = texture(gas, uv);
    fragColor = uFrame < 1.5 ? now : mix(prev, now, 0.35);
}
