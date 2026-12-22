// Beam: one quad per segment between consecutive waveform samples, wide
// enough for the beam's halo. Shared by the persistence and live passes.
// Instances come in blocks of SEGMENTS (phosphor.glsl): the trace; its
// twin, drawn only while a snare splits the trace; the kick's echo, drawn
// only just after a kick; then one more, the key spot, where the beam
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
flat out float vPale;   // 0..1 how far the colour goes to white (the echo)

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
    vPale = 0.0;
}

vec2 quadCorner() {
    return vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
}

// The key spot: at each note on the keyboard the beam parks for an instant
// on a dial round the scope, at its pitch's place (low notes on the left,
// rising over the top, high notes on the right), so the phosphor keeps a
// short trail of dots that follows the melody. The mark flashes white at
// the note and settles to the note's colour.
void keySpot() {
    vec4 kb = evGet(EV_PITCH);
    float ping = notePing();
    if (ping < 0.01) {
        hide();
        return;
    }
    float ang = mix(1.25 * PI, -0.25 * PI, 0.5 + 0.5 * kb.g);
    vec2 c = 0.5 * uResolution + vec2(cos(ang), sin(ang)) * 0.85 * scopeRadius();
    float radius = max(22.0 * pxScale() * smallScale(), 1.5);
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
    vPale = noteFlash();
    gl_Position = vec4((c + local) / uResolution * 2.0 - 1.0, 0.0, 1.0);
}

void main() {
    int block = gl_InstanceID / SEGMENTS;
    if (block >= BLOCKS) {
        keySpot();
        return;
    }
    bool twin = block == BLOCK_TWIN;
    bool echo = block == BLOCK_ECHO;
    int i = gl_InstanceID - block * SEGMENTS;

    // The snare splits the trace into two that fly apart sideways (tilted
    // one way, then the other, at alternate snares) and slide back.
    vec4 snare = evGet(EV_SNARE);
    float split = snareSplit();
    // The kick's echo: a pale copy of the trace that starts a little
    // larger than the swollen trace and bursts outwards as it fades.
    vec2 burst = kickEcho();
    if ((twin && split < 0.01) || (echo && burst.y < 0.02)) {
        hide();
        return;
    }
    float tilt = mod(snare.a, 2.0) < 0.5 ? 0.3 : -0.3;
    vec2 apart = vec2(cos(tilt), sin(tilt)) * split * 0.55 * scopeRadius();
    vec2 centre = beamCentre() + (echo ? vec2(0.0) : (twin ? apart : -apart));

    float grow = traceScale() * (echo ? 1.3 + 0.9 * burst.x : 1.0);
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
    float glint = block == 0 ? pick * hatGlint() : 0.0;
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
    // The echo is extra light, spread thin over a large figure.
    float shown = smoothstep(0.01, 0.1, split);
    vShare = echo ? 0.9 * burst.y : (twin ? 0.5 * shown : 1.0 - 0.5 * shown);
    vTint = echo ? 0.0 : noteTurn(evGet(EV_PITCH).g) * noteColour();
    vHot = echo ? 0.0 : snareHeat();
    vGlint = glint;
    vSpot = 0.0;
    // The kick whitens the trace for a moment (its own colour, distinct
    // from the snare's amber); the echo is white.
    vPale = echo ? 0.9 : 0.45 * kickSwell();
    vec2 p = a + t * local.x + n * local.y;
    gl_Position = vec4(p / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
