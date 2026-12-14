// Silk: N ribbons wound around a common axis (a helix seen from the side),
// each also turning over along its length. For every pixel each ribbon is
// evaluated analytically (centre, apparent width, depth, surface normal),
// then the hits are composited back to front. Shading is a soft diffuse
// term plus a sheen highlight that sweeps across the ribbon as it turns,
// with fine thread texture and treble glints.

const int MAX_R = 6;
const float TILT = -0.22;     // the helix runs gently uphill

struct Hit {
    float z;
    vec4 c;   // premultiplied
};

void main() {
    vec2 p = centered();
    float px = 2.0 / uResolution.y;
    vec2 q = rot(TILT) * p;
    bool transparent = uTransparent > 0.5;

    float T = uMusicTime * p_speed;
    vec4 env = texture(flow, vec2(0.5, 0.5));
    float slowBass = env.b;
    float slowE = env.a;
    float mids = clamp(0.6 * uMid + 0.4 * uLowMid, 0.0, 1.0) * (1.0 - uSilence);
    // Overall drive: loud passages with busy mids (drops) read biggest.
    float drive = clamp(0.55 * slowE + 0.9 * mids, 0.0, 1.0);

    // Beat wave: uBeat = (1 - age / 0.25 s)^2, so `ba` is the beat's age in
    // 0..1. A swell travels along the ribbons from left to right while the
    // beat decays; its strength eases in and out (0 on the beat frame).
    float ba = 1.0 - sqrt(clamp(uBeat, 0.0, 1.0));
    float bAmp = ba * (1.0 - ba) * 4.0 * step(1e-4, uBeat);

    // Waveform ripple along the axis (tapered towards the edges).
    float u = clamp(q.x / (2.0 * uAspect) + 0.5, 0.0, 1.0);
    vec2 wv = texture(flow, vec2(u, 0.5)).rg;
    float taper = smoothstep(0.0, 0.25, u) * smoothstep(1.0, 0.75, u);

    // The shared axis: a slow S-curve.
    float axisY = 0.1 * sin(q.x * 0.9 - T * 0.25) + 0.05 * sin(q.x * 2.1 + T * 0.4);
    float axisD = 0.09 * cos(q.x * 0.9 - T * 0.25) + 0.105 * cos(q.x * 2.1 + T * 0.4);
    float front = mix(-0.3, 1.3, ba);
    float bWave = bAmp * exp(-(u - front) * (u - front) / 0.02);
    // Energy opens the helix (about +50 % from intro to drop), bass swells
    // it a little more and the beat wave bulges it locally.
    float R = 0.2 * (0.8 + 0.5 * slowE + 0.35 * drive) * (1.0 + 0.2 * slowBass) * (1.0 + 0.3 * bWave + 0.05 * bAmp);
    float kh = 1.8;                                   // helix phase per unit

    vec3 L = normalize(vec3(-0.45, 0.75, 0.55));
    vec3 H = normalize(L + vec3(0.0, 0.0, 1.0));

    int n = clamp(p_ribbons, 2, MAX_R);
    Hit hits[MAX_R];
    int count = 0;
    for (int i = 0; i < MAX_R; i++) {
        if (i >= n) {
            break;
        }
        float fi = float(i);
        float phi = fi * TAU / float(n) + q.x * kh - T * 0.5;
        float wave = (i % 2 == 0 ? wv.x : wv.y) * 0.3 * taper;
        float cy = axisY + R * sin(phi) + wave;
        float z = R * cos(phi);
        float slope = axisD + R * kh * cos(phi);
        float dPerp = (q.y - cy) / sqrt(1.0 + slope * slope);

        // Turning over along its length (mids twist it a little more).
        // Turning over along its length: energy and mids twist it more.
        float th = q.x * 1.7 * p_twist * (0.85 + 0.45 * slowE + 0.2 * mids) + T * 0.35 + fi * 1.9;
        // Bass swells the ribbons (about +30 %).
        float W = 0.1 * p_width * (1.0 + 0.35 * z / R) * (1.0 + 0.3 * slowBass + 0.15 * bWave);
        float ct = cos(th);
        float w = W * max(abs(ct), 0.035);
        // Anti-aliased edge from the screen-space gradient of the edge
        // function (the width changes quickly where the ribbon turns over,
        // so a fixed 1 px ramp leaves stair-steps there).
        float edgeF = w - abs(dPerp);
        float cover = clamp(edgeF / max(fwidth(edgeF), 0.5 * px) + 0.5, 0.0, 1.0);
        if (cover <= 0.0) {
            continue;
        }
        float s = clamp(dPerp / w, -1.0, 1.0);         // across the ribbon

        // Normal: the ribbon's turn plus a soft curl across its width.
        float st = sin(th);
        float curl = 0.45 * s * sign(ct);
        float a = th + curl;
        vec3 nrm = normalize(vec3(-slope * 0.3, -sin(a), cos(a)));
        bool back = ct < 0.0;
        if (nrm.z < 0.0) {
            nrm = -nrm;
        }
        float hue = fi / float(n) + 0.04 * sin(uTime * 0.05 + fi);
        vec3 base = back ? palette(hue + 0.5 / float(n)) * 0.85 : palette(hue);

        float diff = 0.45 + 0.55 * max(dot(nrm, L), 0.0);
        float nh = max(dot(nrm, H), 0.0);
        float sheen = 0.6 * pow(nh, 8.0) + 0.8 * pow(nh, 40.0);
        // Warp threads: fine lines along the ribbon modulate the sheen.
        // (Faded out where they would be finer than about 3 px.)
        float threadPx = 70.0 / TAU * px / max(w, 1e-4);
        float threads = 1.0 - 0.12 * smoothstep(0.35, 0.2, threadPx) * (0.5 + 0.5 * sin(s * 70.0 + fi * 3.0));
        // Treble glints along the highlight.
        vec2 gq = vec2(q.x * 60.0 - T * 3.0, s * 2.5 + fi * 7.0);
        vec2 gc = floor(gq);
        float gd = length((gq - gc - 0.5) * vec2(1.0, 4.0));
        float glint = step(0.9, hash12(gc)) * smoothstep(0.5, 0.0, gd)
                    * (0.5 + 0.5 * sin(uTime * 7.0 + hash12(gc + 1.0) * 40.0));
        // Quiet passages are softer and duller; loud ones glossier. The beat
        // wave brightens the ribbons where it passes.
        float lift = (0.6 + 0.25 * slowE + 0.45 * drive) * (1.0 + 0.45 * bWave);
        vec3 col = base * diff * lift
                 + mix(vec3(1.0), base, 0.35) * sheen * threads * (0.3 + 0.3 * slowE + 0.6 * drive + 0.5 * bWave)
                 + vec3(1.0) * glint * sheen * (0.2 + 1.8 * uTreble);
        // Ribbons further back are a little darker (depth cue).
        float zf = clamp(z / R * 0.5 + 0.5, 0.0, 1.0);
        col *= 0.62 + 0.38 * zf;
        // Edge-on stretches read as thin bright folds.
        col += base * 0.25 * smoothstep(0.25, 0.0, abs(ct));

        float alpha = cover * 0.95 * smoothstep(1.0, 0.85, abs(s) * 0.98 + 0.02 * (1.0 - cover));
        // Depth of this pixel on the ribbon surface.
        float zp = z + s * W * st;
        hits[count] = Hit(zp, vec4(col * alpha, alpha));
        count++;
    }

    // Composite back to front (insertion sort; at most 6 entries).
    for (int i = 1; i < MAX_R; i++) {
        if (i >= count) {
            break;
        }
        Hit h = hits[i];
        int j = i - 1;
        while (j >= 0 && hits[j].z > h.z) {
            hits[j + 1] = hits[j];
            j--;
        }
        hits[j + 1] = h;
    }
    vec4 acc = vec4(0.0);
    for (int i = 0; i < MAX_R; i++) {
        if (i >= count) {
            break;
        }
        acc = hits[i].c + acc * (1.0 - hits[i].c.a);
    }

    float rest = mix(1.0, 0.6, uSilence);
    if (transparent) {
        fragColor = acc * rest;
        return;
    }
    // Velvet backdrop: dark, faintly tinted, a soft light behind the helix.
    float r = length((p - vec2(0.0, 0.05)) * vec2(0.6, 1.0));
    vec3 bg = mix(palette(0.7) * 0.1, palette(0.3) * 0.03, smoothstep(0.0, 1.3, r));
    // A soft glow along the helix that swells with the music.
    float dAxis = abs(q.y - axisY);
    bg += palette(0.6 + 0.1 * sin(uTime * 0.03)) * exp(-dAxis * dAxis / 0.08) * (0.03 + 0.25 * slowE + 0.1 * slowBass + 0.08 * bAmp);
    vec3 col = acc.rgb + bg * (1.0 - acc.a);
    fragColor = vec4(col * rest, 1.0);
}
