// Liquid chrome: smooth-union metaballs with a spectrum-driven surface,
// sphere traced (bounded steps, bounding-sphere early-out), reflecting a
// procedural studio (softboxes and coloured gel strips) with a thin-film
// tint. A glossy floor reflects the blob.

const int STEPS = 56;
const int REFL_STEPS = 28;
const float FLOOR_Y = -1.25;
const float BOUND = 2.1;

float gT;        // animation time
float gBass;
float gEnergy;
float gSwell;    // eased beat envelope (0 on the beat frame)
float gBeatAge;  // 0..1 over the 250 ms after a beat
float gWaves[3]; // low / mid / high spectrum

// Blob centre i.
vec3 blobPos(int i, float n) {
    float fi = float(i);
    float a = gT * (0.23 + 0.07 * fi) + fi * TAU / n;
    float b = gT * (0.17 + 0.05 * fi) + fi * 1.3;
    float spread = 0.8 - 0.22 * gBass;
    return vec3(cos(a) * spread, sin(b) * 0.45, sin(a) * spread * 0.7);
}

float sdScene(vec3 p) {
    int n = clamp(p_blobs, 2, 7);
    float fn = float(n);
    float d = 1e9;
    for (int i = 0; i < 7; i++) {
        if (i >= n) {
            break;
        }
        // Bass swells the blobs (about +20 % volume at full bass).
        float r = (0.33 + 0.07 * sin(float(i) * 2.7)) * (1.0 + 0.07 * gBass + 0.05 * gSwell);
        d = smin(d, length(p - blobPos(i, fn)) - r, 0.42);
    }
    // Surface waves from the spectrum (coarse = bass .. fine = treble) and a
    // ripple that travels outwards after each beat.
    float rl = length(p);
    vec3 q = p / max(rl, 1e-4);
    float w = gWaves[0] * 0.05 * sin(4.0 * q.x + 3.0 * q.y + gT * 1.3)
            + gWaves[1] * 0.03 * sin(9.0 * q.y + 7.0 * q.z - gT * 2.1)
            + gWaves[2] * 0.014 * sin(19.0 * q.z + 17.0 * q.x + gT * 3.7);
    // Beat: a ripple ring that runs outwards over the surface (eased in and
    // out, so it reads as a wave rather than a flash).
    float rf = 0.25 + 1.3 * gBeatAge;
    w += gSwell * 0.045 * exp(-pow((rl - rf) / 0.22, 2.0)) * sin((rl - rf) * 22.0);
    // (Direction-based waves pinch into a pinwheel near the origin: fade
    // them out there.)
    return d + w * p_ripples * smoothstep(0.05, 0.5, rl);
}

// Tetrahedron differences, after Inigo Quilez, "Normals for an SDF" (MIT).
vec3 calcNormal(vec3 p) {
    const vec2 k = vec2(1.0, -1.0);
    const float e = 0.0025;
    return normalize(k.xyy * sdScene(p + k.xyy * e) + k.yyx * sdScene(p + k.yyx * e)
                   + k.yxy * sdScene(p + k.yxy * e) + k.xxx * sdScene(p + k.xxx * e));
}

// Ray/sphere: entry and exit distances (exit < 0 if missed).
vec2 sphereHit(vec3 ro, vec3 rd, float r) {
    float b = dot(ro, rd);
    float c = dot(ro, ro) - r * r;
    float h = b * b - c;
    if (h < 0.0) {
        return vec2(-1.0);
    }
    h = sqrt(h);
    return vec2(-b - h, -b + h);
}

// Sphere trace inside the bounding sphere. Returns distance or -1.
float trace(vec3 ro, vec3 rd, int steps) {
    vec2 bs = sphereHit(ro, rd, BOUND);
    if (bs.y < 0.0) {
        return -1.0;
    }
    float t = max(bs.x, 0.0);
    // Remember the closest approach: rays that graze the surface or run out
    // of steps near it count as hits (otherwise silhouettes and the creases
    // where blobs merge get speckled with misses).
    float best = 1e9;
    float tBest = -1.0;
    for (int i = 0; i < STEPS; i++) {
        if (i >= steps) {
            break;
        }
        float d = sdScene(ro + rd * t);
        if (d < 0.001 * t) {
            return t;
        }
        if (d < best) {
            best = d;
            tBest = t;
        }
        // The surface waves make the field slightly non-Lipschitz: under-step.
        t += d * 0.7;
        if (t > bs.y) {
            break;
        }
    }
    return best < 0.012 ? tBest : -1.0;
}

// Procedural studio seen in direction d (what the metal reflects).
vec3 studio(vec3 d) {
    float az = atan(d.x, d.z);
    // Grey sweep: brighter above, a mid-grey floor below.
    vec3 c = mix(vec3(0.07), vec3(0.28), smoothstep(-0.2, 0.9, d.y));
    // Floor: a soft pool of light under the subject, darker far away.
    c = mix(c, vec3(0.16) + palette(0.5) * 0.05, smoothstep(0.0, -0.3, d.y));
    c += vec3(0.25) * smoothstep(-0.55, -0.95, d.y);
    c *= mix(vec3(1.0), palette(0.25) * 2.0, 0.3);
    // Big overhead softbox.
    float top = smoothstep(0.45, 0.65, d.y) * smoothstep(0.8, 0.5, abs(d.x)) * smoothstep(0.85, 0.45, abs(d.z + 0.1));
    c += vec3(1.0, 0.98, 0.95) * top * 2.8;
    // A large white bounce card on the right, a dimmer one on the left.
    float card = smoothstep(0.35, 0.2, abs(az - 1.2)) * smoothstep(-0.25, 0.0, d.y) * smoothstep(0.55, 0.3, d.y);
    c += vec3(0.9) * card * 1.1;
    float card2 = smoothstep(0.3, 0.15, abs(az + 2.4)) * smoothstep(-0.2, 0.05, d.y) * smoothstep(0.45, 0.25, d.y);
    c += vec3(0.6) * card2 * 0.6;
    // Coloured gel strips: cool on the left, warm behind on the right.
    float s1 = exp(-pow((az + 1.15) / 0.1, 2.0)) * smoothstep(-0.25, 0.1, d.y) * smoothstep(0.8, 0.4, d.y);
    float s2 = exp(-pow((az - 2.3) / 0.14, 2.0)) * smoothstep(-0.3, 0.0, d.y) * smoothstep(0.8, 0.5, d.y);
    c += palette(0.5) * s1 * 2.6 * (0.7 + 0.6 * gWaves[1]);
    c += palette(0.78) * s2 * 2.2 * (0.7 + 0.6 * gWaves[0]);
    // Warm horizon line and a small hot kicker light.
    c += palette(1.0) * 0.45 * exp(-abs(d.y + 0.02) * 25.0);
    float kick = exp(-pow((az - 0.5) / 0.06, 2.0) - pow((d.y - 0.3) / 0.06, 2.0));
    c += vec3(1.0) * kick * 3.0;
    // A wide strip from the palette's hot end behind the subject.
    float hot = exp(-pow((abs(az) - 2.9) / 0.25, 2.0)) * smoothstep(-0.1, 0.15, d.y) * smoothstep(0.7, 0.35, d.y);
    c += mix(palette(0.92), vec3(1.0), 0.3) * hot * 2.0;
    // The whole studio lifts with the music (and swells on beats).
    return c * (0.7 + 0.8 * gEnergy + 0.2 * gSwell);
}

// The visible backdrop (the lights are off camera): a dark cove that the
// floor fades into, with a soft glow behind the subject.
vec3 backdrop(vec3 d, vec2 p) {
    float spot = exp(-dot(p - vec2(0.0, 0.1), p - vec2(0.0, 0.1)) * 1.3);
    vec3 c = mix(palette(0.08) * 0.3, palette(0.22) * 0.6, spot);
    c += palette(0.5) * (0.02 + 0.1 * gEnergy) * spot * (1.0 + gBass);
    return c;
}

// Chrome with a thin-film tint: reflection of the studio.
vec3 shadeMetal(vec3 p, vec3 rd, vec3 n) {
    vec3 r = reflect(rd, n);
    float ndv = clamp(dot(n, -rd), 0.0, 1.0);
    float fres = 0.65 + 0.35 * pow(1.0 - ndv, 4.0);
    vec3 env = studio(r);
    // Thin-film interference: hue follows the viewing angle and the mids.
    // (A smooth cosine sweep, not fract(), so the hue never wraps abruptly;
    // faded out at the grazing rim, where it would alias at half resolution.)
    float film = 0.5 + 0.5 * cos(TAU * (0.15 + 1.3 * (1.0 - ndv) + 0.3 * gWaves[1] + 0.03 * gT));
    vec3 tint = palette(0.45 + 0.55 * film) * 1.4 + 0.15;
    float irid = p_iridescence * (0.35 + 0.65 * (1.0 - ndv)) * smoothstep(0.02, 0.25, ndv);
    vec3 col = env * mix(vec3(0.9), tint, irid);
    // Occlusion where blobs meet (cheap: one step along the normal).
    float ao = clamp(sdScene(p + n * 0.12) / 0.12, 0.0, 1.0);
    return col * fres * (0.55 + 0.45 * ao);
}

void main() {
    vec2 p = centered(vUv);
    gT = uMusicTime * p_speed;
    float alive = 1.0 - uSilence;
    gBass = uBass * alive;
    gEnergy = uEnergy * alive;
    // uBeat = (1 - age / 0.25 s)^2.
    gBeatAge = 1.0 - sqrt(clamp(uBeat, 0.0, 1.0));
    gSwell = uBeat > 0.0 ? sin(PI * gBeatAge) * (1.0 - gBeatAge) * 1.55 * alive : 0.0;
    gWaves[0] = band(0.0, 0.25) * alive;
    gWaves[1] = band(0.25, 0.6) * alive;
    gWaves[2] = band(0.6, 1.0) * alive;

    // Camera: a slow orbit around the blob.
    float ca = 0.12 * gT + 0.4;
    vec3 ro = vec3(2.95 * sin(ca), 0.4, 2.95 * cos(ca));
    vec3 ta = vec3(0.0, -0.05, 0.0);
    vec3 fw = normalize(ta - ro);
    vec3 rt = normalize(cross(fw, vec3(0.0, 1.0, 0.0)));
    vec3 up = cross(rt, fw);
    vec3 rd = normalize(fw * 2.2 + rt * p.x + up * p.y);

    vec3 col;
    float t = trace(ro, rd, STEPS);
    if (t > 0.0) {
        vec3 pos = ro + rd * t;
        col = shadeMetal(pos, rd, calcNormal(pos));
    } else if (rd.y < 0.0 && (FLOOR_Y - ro.y) / rd.y > 0.0) {
        // Floor: a soft pool of light under the subject (no mirror image of
        // the blob: it would be cut off by the bottom of the frame).
        float tf = (FLOOR_Y - ro.y) / rd.y;
        vec3 fp = ro + rd * tf;
        float under = exp(-dot(fp.xz, fp.xz) * 0.6);
        col = palette(0.06) * 0.25 + backdrop(vec3(rd.x, -rd.y, rd.z), p) * 0.3
            + palette(0.5) * (0.03 + 0.05 * gEnergy) * under * (0.5 + gBass);
        // Fade the floor into the backdrop with distance (no hard horizon).
        col = mix(col, backdrop(rd, p), smoothstep(4.0, 11.0, tf));
    } else {
        col = backdrop(rd, p);
    }
    col *= mix(1.0, 0.75, uSilence);
    fragColor = vec4(col, 1.0);
}
