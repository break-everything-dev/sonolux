// Shared by the waterfall passes.

// Layout of the hit buffer (one row of H_COUNT texels, written by
// hits.frag; keep its size in preset.toml in step):
// 0-3: kick, snare, hi-hat and note trackers: (seconds since the last hit,
//      the pulse last frame, strength of the last hit, hits so far)
// 4: (riser build-up 0..1, openness after a riser 0..1, seconds since a
//    drop cleared a build-up, how big that build-up was 0..1)
// 5: (slow bass, kick impulse, kick surge 0..1.5, a riser's shimmer phase)
// then the most recent hits of each kind, newest in slot (hits so far mod
// slots): drums (seconds since, strength, 0, 0), notes (seconds since,
// strength, pitch on the spectrum axis, 0).
const int H_KICK = 0;
const int H_SNARE = 1;
const int H_HAT = 2;
const int H_NOTE = 3;
const int H_STATE = 4;
const int H_SLOW = 5;
const int H_KICKS = 6;
const int N_KICKS = 4;
const int H_SNARES = H_KICKS + N_KICKS;
const int N_SNARES = 3;
const int H_HATS = H_SNARES + N_SNARES;
const int N_HATS = 4;
const int H_NOTES = H_HATS + N_HATS;
const int N_NOTES = 12;
const int H_COUNT = H_NOTES + N_NOTES;

// The spectrum history gains 60 rows a second; history(x, age) reaches
// back 255 rows. The row buffer (rows.frag) has one texel per history row,
// newest first.
const float ROWS_PER_SEC = 60.0;
const float HISTORY_SPAN = 255.0;

// The very top of the analysed range is usually empty; the plane stops a
// bit short of it.
const float SPAN = 0.93;
