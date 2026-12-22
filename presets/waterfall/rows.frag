// Waterfall marks, one texel per history row (x = 0 the newest row .. 255
// the oldest), from the recent hits in the hit buffer:
// y = 0: how hot each drum makes the row (kick, snare, hi-hat; above 1 on
//        the row where the hit landed: a white-hot rim) and how much the
//        row cools because a drop has cleared the build-up before it;
// y = 1: the nearest note onset, as (pitch, strength, rows from its onset
//        row, seconds since the note), strength 0 when none is near;
// y = 2: how the drum marks change from 2.5 rows newer to 2.5 rows older
//        (kick, snare, hi-hat), for the relief lighting.
// The main pass reads them where it reads the history, so every mark falls
// with the sound it belongs to.
#include "waterfall.glsl"

// One drum hit's heat on row j. The rows heard just after the hit (its
// body) glow hot and cool as they fall; while the hit is fresh the glow
// also splashes a little way down from the newest edge, so it lands at
// once. The row where it landed carries a bright rim.
float drumMark(float j, vec4 s, float bodyRows, float cooling) {
    if (s.y <= 0.0 || s.x > 4.0) {
        return 0.0;
    }
    float d = j - s.x * ROWS_PER_SEC;   // > 0: older than the hit
    float body = d <= 0.0 ? smoothstep(-bodyRows, 0.0, d) : 0.0;
    float reach = 1.0 + 7.0 * exp(-s.x / 0.1);
    float splash = d > 0.0 ? exp(-d * d / (reach * reach)) : 0.0;
    float rim = exp(-d * d / 0.6) * exp(-s.x / 0.4);
    return (0.5 + 0.5 * s.y) * (exp(-s.x / cooling) * max(body, splash) + 0.8 * rim);
}

// The marks of each drum (kick, snare, hi-hat) on row j. After a riser
// the kick and snare marks last longer, so a drop shows more of its beat
// down the waterfall.
vec3 drums(float j, float open) {
    float longer = 1.0 + 0.6 * open;
    float kick = 0.0;
    for (int i = 0; i < N_KICKS; i++) {
        kick = max(kick, drumMark(j, texelFetch(hits, ivec2(H_KICKS + i, 0), 0), 10.0, 0.6 * longer));
    }
    float snare = 0.0;
    for (int i = 0; i < N_SNARES; i++) {
        snare = max(snare, drumMark(j, texelFetch(hits, ivec2(H_SNARES + i, 0), 0), 5.0, 0.5 * longer));
    }
    float hat = 0.0;
    for (int i = 0; i < N_HATS; i++) {
        hat = max(hat, drumMark(j, texelFetch(hits, ivec2(H_HATS + i, 0), 0), 2.5, 0.2));
    }
    return vec3(kick, snare, hat);
}

void main() {
    int x = int(gl_FragCoord.x);
    int y = int(gl_FragCoord.y);
    float j = float(x);
    vec4 st = texelFetch(hits, ivec2(H_STATE, 0), 0);

    if (y == 0) {
        // A drop clears the build-up: rows older than the drop cool,
        // easing in over a few frames (no flash).
        float jc = st.z * ROWS_PER_SEC;
        float cool = st.w * smoothstep(0.0, 0.3, st.z) * smoothstep(jc - 1.5, jc + 1.5, j);
        fragColor = vec4(drums(j, st.y), cool);
    } else if (y == 2) {
        fragColor = vec4(drums(j + 2.5, st.y) - drums(max(j - 2.5, 0.0), st.y), 0.0);
    } else {
        vec4 best = vec4(0.0, 0.0, 100.0, 100.0);
        for (int i = 0; i < N_NOTES; i++) {
            vec4 s = texelFetch(hits, ivec2(H_NOTES + i, 0), 0);
            float d = j - s.x * ROWS_PER_SEC;
            // Bright as the key is struck, then a gentler afterglow while it
            // falls, gone before the far end.
            float amp = s.y * (0.3 + 0.7 * exp(-s.x / 0.6)) * (1.0 - smoothstep(1.6, 2.8, s.x));
            if (amp > 0.01 && abs(d) < 9.0 && abs(d) < abs(best.z)) {
                best = vec4(s.z, amp, d, s.x);
            }
        }
        if (best.y <= 0.0) {
            best = vec4(0.0, 0.0, 100.0, 100.0);
        }
        fragColor = best;
    }
}
