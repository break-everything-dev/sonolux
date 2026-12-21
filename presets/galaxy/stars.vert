// Galaxy stars: one point sprite per star. Bulge stars swarm round the core
// on tilted circular orbits; disk stars follow the density-wave ellipses.
#include "galaxy.glsl"

out vec3 vColor;        // peak colour (HDR)
flat out float vSigma;  // gaussian radius in pixels
flat out float vSpike;  // diffraction spike strength (bright stars only)
flat out float vSize;   // point size in pixels

void main() {
    int id = gl_InstanceID;
    float h0 = galHash(id, 0.11);
    float h1 = galHash(id, 1.37);
    float h2 = galHash(id, 2.71);
    float h3 = galHash(id, 3.93);
    float h4 = galHash(id, 5.17);
    float h5 = galHash(id, 6.61);
    float T = p_speed * uMusicTime;

    vec3 p;
    float crowd = 1.0;
    float a;
    bool bulge = h0 < 0.1;
    if (bulge) {
        // Bulge: compact, puffy, turning as a whole.
        a = 0.015 - 0.075 * log(1.0 - 0.985 * h1);
        float z = h2 * 2.0 - 1.0;
        float ang = h3 * TAU - 0.9 * T * (0.25 + 0.75 * exp(-a / 0.08));
        float rr = sqrt(max(1.0 - z * z, 0.0));
        p = vec3(rr * cos(ang), rr * sin(ang), z * 0.7) * a;
    } else {
        // Disk: exponential profile out to about the rim.
        a = 0.04 - 0.36 * log(1.0 - 0.95 * h1);
        float phi = galPhase(a, h2 * TAU);
        vec2 q = galEllipse(a, phi);
        crowd = galCrowd(a, phi);
        // A little scatter so arms read as star clouds, not lines.
        q += vec2(galGauss(h3, h4), galGauss(h4, h5)) * (0.006 + 0.018 * a);
        float thick = 0.018 + 0.06 * exp(-a / 0.12);
        p = vec3(q, galGauss(h5, h3) * thick);
    }

    vec3 s = galProject(p);
    float ndcX = s.x / uAspect;
    gl_Position = vec4(ndcX, s.y, 0.0, 1.0);

    // Brightness: mostly faint, a few bright. Arm stars are young and bright.
    float arm = smoothstep(1.0, 2.8, crowd);
    float b = 0.045 + 0.32 * pow(h4, 7.0) + 1.4 * pow(h3, 60.0);
    if (!bulge) {
        b *= 0.4 + 1.4 * arm;
    } else {
        b *= 0.45;
    }
    // Inner disk is dense; keep it from saturating into a flat white blob.
    b *= mix(0.55, 1.0, smoothstep(0.0, 0.35, a));

    // The spectrum lights the disk by radius: a note shows as a bright band
    // of orbits, bass near the core and treble at the rim.
    float level = bulge ? 0.5 : spectrum(galSpectrumX(a));
    b *= 0.5 + 1.1 * level;

    // Snare: the arms (young stars) flash.
    b *= 1.0 + 1.3 * uSnare * arm;

    // Hi-hats: a different few stars glitter on every hit.
    float pick = hash12(vec2(float(id), floor(uTime * 24.0)));
    b += step(0.97, pick) * uHat * (0.35 + 0.9 * h4);

    float alive = mix(1.0, 0.55, uSilence) * (1.0 + 2.2 * galRing(a));
    b *= alive * 1.5 * (0.6 + 0.6 * uEnergy);

    // Colour: warm old stars in the bulge, palette mid-tones in the arms.
    float t;
    if (bulge) {
        t = 0.84 + 0.16 * h5;
    } else {
        // Arms: young, blue (palette's cool middle); between them older,
        // paler stars drifting towards the warm end.
        t = mix(0.5 + 0.35 * h5, 0.36 + 0.18 * h5, arm) + 0.06 * uMid;
    }
    vec3 col = mix(palette(clamp(t, 0.0, 1.0)), vec3(1.0), 0.18 + 0.5 * pow(h4, 4.0));

    float px = galPx();
    float sigma = (0.5 + 0.55 * sqrt(b)) * px;
    float spike = smoothstep(0.55, 1.2, b) * (0.35 + 0.9 * uHat);
    float size = spike > 0.0 ? 16.0 * px : 2.0 * ceil(sigma * 2.4) + 1.0;
    size = max(size, 2.0);
    // Closer stars are a touch larger (perspective).
    size *= clamp(GAL_CAM_DIST / s.z, 0.7, 1.4);

    vColor = col * b;
    vSigma = max(sigma, 0.6);
    vSpike = spike;
    vSize = size;
    gl_PointSize = size;
}
