// Hyperspace beacons: one quad per recent note. Each note lights a beacon,
// a bright star with four rays, at the height of its pitch (low notes
// below the vanishing point, high ones above it), on alternate sides, a
// little way ahead; the flight then carries it past you, so a melody
// climbs and falls through the starfield.
#include "hyperspace.glsl"

out vec2 vLocal;          // pixels from the beacon's centre
flat out float vSize;     // core radius, px
flat out float vRay;      // ray length, px
flat out vec3 vColor;
flat out float vBright;
flat out float vAge;      // seconds since the note

void main() {
    int i = gl_InstanceID;
    vec4 st = hsFlight();
    vec4 mo = hsState(S_MOTION);
    vec4 bc = hsState(S_BEACONS + i);
    float build = mo.y;
    float open = mo.z;

    // Bright as the key is struck, then a dimmer afterglow, so each note of
    // a fast run shows on its own; gone before its slot is reused. In a
    // riser the analyzer finds fewer notes, so the afterglow lasts longer.
    float amp = bc.w * (0.75 * exp(-bc.z / 0.12) + 0.4 * exp(-bc.z / (0.45 + 0.6 * build)));
    amp *= 1.0 - smoothstep(0.75, 0.98, bc.z);

    // Depth: lit a little ahead, it drifts closer with the cruising speed.
    float z = bc.x - bc.z * 0.6 * min(st.z, 2.5);
    float side = (i & 1) == 0 ? -1.0 : 1.0;
    // Placed by pitch whatever the field's roll, so heights stay readable.
    vec2 q = vec2(side * 1.1, mix(-1.3, 1.3, bc.y));
    vec2 s = hsProject(q, max(z, HS_NEAR));
    vec2 centre = (s * vec2(1.0 / uAspect, 1.0) * 0.5 + 0.5) * uResolution;

    // Fade out as it rushes past.
    amp *= smoothstep(HS_NEAR, HS_NEAR + 0.5, z);
    // Brighter and bigger as a riser builds and after one, so they show
    // through the long streaks of a riser and a drop.
    float boost = max(build, open);
    amp *= (1.0 + 1.2 * boost) * mix(1.0, 0.5, uSilence);

    float pxs = uResolution.y / 540.0;
    vSize = (11.0 + 9.0 / max(z, 0.5)) * pxs * (1.0 + 0.45 * boost);
    vRay = (60.0 + 110.0 * clamp(amp, 0.0, 1.5)) * pxs;

    // Colour by pitch from the palette, at an even brightness, so low and
    // high notes differ in colour, not in how bright they are.
    vec3 c = mix(palette(mix(0.45, 0.9, bc.y)), vec3(1.0), 0.3);
    c *= 0.9 / max(luma(c), 0.05);
    vColor = c;
    vBright = amp;
    vAge = bc.z;

    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    float m = max(vRay, vSize * 9.0) + vSize * 4.0;
    vLocal = mix(vec2(-m), vec2(m), corner);
    vec2 p = centre + vLocal;
    gl_Position = amp > 0.01 && z > HS_NEAR ? vec4(p / uResolution * 2.0 - 1.0, 0.0, 1.0) : vec4(2.0, 2.0, 2.0, 1.0);
}
