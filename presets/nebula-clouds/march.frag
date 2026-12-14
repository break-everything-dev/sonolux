// Nebula Clouds ray march (reduced resolution, temporally smoothed).
// Emission-absorption through 3D fbm gas; the gas glows by the light of the
// nearest hidden stars, the bass brightens them all and beat envelopes
// flare one star (and its region) at a time.
#include "nebula.glsl"

float gasDensity(vec3 p) {
    vec3 q = p * 0.55 + vec3(0.0, 0.0, uTime * 0.006);
    float n = fbm(q, 3);
    // Large-scale voids so the flight passes through clearings and walls.
    float big = noise(p * 0.08 + vec3(uSeed * 9.0));
    float d = smoothstep(0.02, 0.4, n + 0.28 * big - 0.04);
    return d * p_density;
}

void main() {
    vec2 uv = gl_FragCoord.xy / uResolution;
    vec2 s = (uv * 2.0 - 1.0) * vec2(uAspect, 1.0);
    vec3 ro = nebCamPos();
    float yaw = 0.18 * sin(nebTravel() * 0.05);
    float pitch = 0.1 * sin(nebTravel() * 0.037 + 2.0);
    vec3 rd = normalize(vec3(s * 0.75, 1.0));
    rd.yz = rot(pitch) * rd.yz;
    rd.xz = rot(yaw) * rd.xz;

    float cell0 = floor(ro.z / NEB_CELL);
    // Flash envelope per light slot.
    vec4 env = vec4(texelFetch(lights, ivec2(0, 0), 0).r, texelFetch(lights, ivec2(1, 0), 0).r,
                    texelFetch(lights, ivec2(2, 0), 0).r, texelFetch(lights, ivec2(3, 0), 0).r);
    float alive = mix(1.0, 0.45, uSilence);
    float bassGlow = 0.55 + 0.9 * uBass;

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
        float dt = 0.22 + t * 0.06;
        float d = gasDensity(p);
        if (d > 0.002) {
            // Light from the two nearest hidden stars along z.
            float c = floor(p.z / NEB_CELL);
            vec3 light = vec3(0.0);
            for (int j = 0; j < 2; j++) {
                float cj = c + float(j) - (fract(p.z / NEB_CELL) < 0.5 ? 1.0 : 0.0);
                vec4 st = nebStar(cj);
                int slot = int(mod(cj, 4.0));
                float flash = slot == 0 ? env.x : (slot == 1 ? env.y : (slot == 2 ? env.z : env.w));
                vec3 dl = p - st.xyz;
                float r2 = dot(dl, dl);
                float fall = 1.0 / (1.0 + r2 * 0.3) + 1.5 * exp(-r2 * 2.5);
                float I = st.w * bassGlow + 2.4 * flash * p_flashes;
                // Hotter (whiter) close to the star, deeper colour further out.
                vec3 lc = mix(palette(0.4 + 0.08 * st.w), palette(0.64), smoothstep(0.15, 0.7, fall));
                lc = mix(lc, palette(0.92), smoothstep(0.9, 2.0, fall));
                light += lc * I * fall;
            }
            // Faint self-glow of the gas everywhere, plus starlight.
            vec3 ambient = palette(0.38) * 0.12;
            vec3 em = (light * 1.6 + ambient) * d;
            acc += T * em * dt * 1.8 * alive;
            T *= exp(-d * dt * 2.6);
        }
        t += dt;
    }
    vec4 now = vec4(acc, T);
    vec4 prev = texture(gas, uv);
    fragColor = uFrame < 1.5 ? now : mix(prev, now, 0.35);
}
