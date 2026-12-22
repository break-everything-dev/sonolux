// Beam: one quad per segment between consecutive waveform samples, wide
// enough for the beam's halo. Shared by the persistence and live passes.
// Instances 0..1022 are the trace; 1023..2045 its twin, drawn only while a
// snare splits the trace; the last one is the key spot, where the beam
// parks for an instant at each note (see keySpot()).
#include "phosphor.glsl"

out vec2 vLocal;        // px: x along the segment from its start, y across
flat out float vLen;    // segment length, px
flat out float vRadius; // halo radius, px
flat out float vT;      // 0..1 position of the segment in the trace
flat out float vShare;  // share of the beam's light on this trace
flat out float vTint;   // hue turn of the latest note's colour
flat out float vHot;    // 0..1 how far the snare's amber has taken over
flat out float vGlint;  // 0..1 a hi-hat glint at the segment's start
flat out float vSpot;   // > 0 only for the key spot: its strength

// Nothing drawn: every corner off screen.
void hide() {
    gl_Position = vec4(2.0, 2.0, 0.0, 1.0);
    vLocal = vec2(0.0);
    vLen = 0.0;
    vRadius = 0.0;
    vT = 0.0;
    vShare = 0.0;
    vTint = 0.0;
    vHot = 0.0;
    vGlint = 0.0;
    vSpot = 0.0;
}

vec2 quadCorner() {
    return vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
}

// The key spot: at each note on the keyboard the beam parks for an instant
// on a dial round the scope, at its pitch's place (low notes on the left,
// rising over the top, high notes on the right), so the phosphor keeps a
// short trail of dots that follows the melody.
void keySpot() {
    vec4 kb = evGet(EV_PITCH);
    float ping = notePing();
    if (ping < 0.01) {
        hide();
        return;
    }
    float ang = mix(1.25 * PI, -0.25 * PI, 0.5 + 0.5 * kb.g);
    vec2 c = 0.5 * uResolution + vec2(cos(ang), sin(ang)) * 0.85 * scopeRadius();
    float radius = max(12.0 * pxScale() * smallScale(), 1.5);
    vec2 local = (quadCorner() * 2.0 - 1.0) * radius;
    vLocal = local;
    vLen = 0.0;
    vRadius = radius;
    vT = 0.0;
    vShare = 1.0;
    vTint = noteTurn(kb.g);
    vHot = 0.0;
    vGlint = 0.0;
    vSpot = ping;
    gl_Position = vec4((c + local) / uResolution * 2.0 - 1.0, 0.0, 1.0);
}

void main() {
    if (gl_InstanceID >= 2 * SEGMENTS) {
        keySpot();
        return;
    }
    bool twin = gl_InstanceID >= SEGMENTS;
    int i = gl_InstanceID - (twin ? SEGMENTS : 0);

    // The snare splits the trace into two that fly apart sideways (tilted
    // one way, then the other, at alternate snares) and slide back.
    vec4 snare = evGet(EV_SNARE);
    float split = snareSplit();
    if (twin && split < 0.01) {
        hide();
        return;
    }
    float tilt = mod(snare.a, 2.0) < 0.5 ? 0.3 : -0.3;
    vec2 apart = vec2(cos(tilt), sin(tilt)) * split * 0.55 * scopeRadius();
    vec2 centre = beamCentre() + (twin ? apart : -apart);

    float grow = traceScale();
    vec2 a = centre + beamOffset(i) * grow;
    vec2 b = centre + beamOffset(i + 1) * grow;
    vec2 d = b - a;
    float len = length(d);
    vec2 t = len > 1e-4 ? d / len : vec2(1.0, 0.0);
    vec2 n = vec2(-t.y, t.x);
    float s = pxScale();
    // A riser defocuses the beam a little: its halo widens as it builds.
    float radius = max(5.0 * s * smallScale(), 1.5) * (1.0 + 0.6 * riserWind());

    // Hi-hats: a few segments, different at each hat, glint white.
    vec4 hat = evGet(EV_HAT);
    float pick = step(hash12(vec2(float(i), hat.a)), 0.02 * smallScale());
    float glint = twin ? 0.0 : pick * hatGlint();
    if (glint > 0.0) {
        radius = max(radius, 9.0 * s * smallScale());
    }

    vec2 corner = quadCorner();
    vec2 local = vec2(mix(-radius, len + radius, corner.x), mix(-radius, radius, corner.y));
    vLocal = local;
    vLen = len;
    vRadius = radius;
    vT = float(i) / 1022.0;
    // The two traces share the beam's light, so the split changes the
    // shape and colour but not the brightness.
    float shown = smoothstep(0.01, 0.1, split);
    vShare = twin ? 0.5 * shown : 1.0 - 0.5 * shown;
    vTint = noteTurn(evGet(EV_PITCH).g) * noteColour();
    vHot = snareHeat();
    vGlint = glint;
    vSpot = 0.0;
    vec2 p = a + t * local.x + n * local.y;
    gl_Position = vec4(p / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
