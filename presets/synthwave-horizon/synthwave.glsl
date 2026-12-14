// Shared by the synthwave passes: terrain layout.

const float Z_NEAR = 0.5;
const float Z_FAR = 26.0;
const float ROAD = 0.5;       // half width of the flat valley
const float SPAN = 5.0;       // width over which the spectrum is laid out
const float XMAX = 16.0;      // terrain heights are stored for |x| in 0..XMAX

// History age (0 = now .. 1 = ~4 s ago) at depth z: newest at the horizon.
float ageAt(float z) {
    return 1.0 - clamp((z - Z_NEAR) / (Z_FAR - Z_NEAR), 0.0, 1.0);
}

// Absolute history row at an age (continuous, wraps every 256 rows).
float rowAtAge(float age) {
    return uHistoryHead * 256.0 - age * 255.0;
}
