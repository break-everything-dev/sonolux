// Shared by the ridgeline shaders.

// Profiles are stored at this resolution, centre (texel 0) to edge.
const int PROFILE_TEXELS = 128;

int lineCount() {
    return clamp(p_lines, 2, 128);
}

// Lines further back are drawn narrower (gentle perspective): width scale
// of line k at depth t = k / (n - 1).
float lineNarrow(float t) {
    return 1.0 - 0.16 * t;
}

// The back line shows the spectrum this many seconds ago (history() reaches
// back 255 rows at 60 rows a second).
const float HISTORY_SEC = 255.0 / 60.0;

// Layout of the hit buffer (one row of H_COUNT texels, written by
// hits.frag; keep its size in preset.toml in step):
// 0-3: kick, snare, hi-hat and note trackers: (seconds since the last hit,
//      the pulse last frame, strength of the last hit, hits so far)
// 4: (riser build-up 0..1, openness after a riser 0..1, seconds since a
//    drop cleared a build-up, how big that build-up was 0..1)
// 5: (kick impulse, kick surge 0..1.5, phase of a riser's static, the
//    note pitch last frame)
// then the most recent hits of each kind, newest in slot (hits so far mod
// slots): (seconds since, strength, pitch on the spectrum axis for notes,
// hits so far when it landed).
const int H_KICK = 0;
const int H_SNARE = 1;
const int H_HAT = 2;
const int H_NOTE = 3;
const int H_STATE = 4;
const int H_SLOW = 5;
const int H_KICKS = 6;
const int N_KICKS = 8;
const int H_SNARES = H_KICKS + N_KICKS;
const int N_SNARES = 3;
const int H_HATS = H_SNARES + N_SNARES;
const int N_HATS = 3;
const int H_NOTES = H_HATS + N_HATS;
const int N_NOTES = 24;
const int H_COUNT = H_NOTES + N_NOTES;
