// Cymatics grains: tiny glowing points. Airborne grains are a touch bigger,
// dimmer and whiter (motion blur); settled grains add up into bright lines.
// The drums move them where they are drawn: the kick's ring wave bulges the
// figure outwards as it runs to the rim, and a snare shivers every grain;
// a note's tap shivers and lights the grains where its pitch sits.
#include "cymatics.glsl"

out vec3 vColor;
flat out float vSigma;
flat out float vSize;

void main() {
    int i = gl_InstanceID;
    vec4 g = texelFetch(sand, ivec2(i % 256, i / 256), 0);
    float alive = 1.0 - uSilence;
    float drop = cymDrop();
    float riser = cymRiser();
    vec2 s = g.xy * cymPlate();

    // Kick: a small punch of the whole figure, and the ring's front pushes
    // the grains it passes outwards (bigger after a drop).
    float kick = cymHit(CYM_KICK, 0.12) * alive;
    float front = cymKickFront(s) * alive;
    vec2 out1 = s / max(length(s), 1e-3);
    s *= 1.0 + 0.025 * kick;
    s += out1 * front * (0.1 + 0.05 * drop);
    // Snare: every grain shivers (the figure turns to glittering dust for a
    // moment); a riser makes the sand tremble harder and harder.
    float snare = cymHit(CYM_SNARE, 0.09) * alive;
    vec2 jit = hash22(vec2(float(i) * 0.53, uFrame + 5.0)) * 2.0 - 1.0;
    float tap = min(cymTap(s, 0.07), 1.0) * alive;
    s += jit * (0.026 * snare + 0.024 * riser * riser + 0.03 * tap);
    gl_Position = vec4(s.x / uAspect, s.y, 0.0, 1.0);

    float px = uResolution.y / 540.0;
    float air = clamp(g.z * 2.0, 0.0, 1.0);
    float h = hash11(float(i) * 0.37);
    float inten = cymIntensity();
    // The drop pushes the sand towards the palette's hot end.
    vec3 col = palette(clamp(0.64 + 0.2 * h + 0.1 * inten + 0.08 * drop, 0.0, 1.0));
    // Notes: the sand a note tapped takes its pitch's colour (deep for low
    // keys, pale for high ones) and glows a little, briefly.
    float tapW = cymTap(s, 0.2) * alive;
    vec3 tapCol = cymTapLight(s, 0.2) / max(tapW, 1e-3);
    col = cymTinted(col, tapCol, clamp(1.2 * tapW, 0.0, 0.9));
    float tapGlow = min(cymTap(s, 0.1), 1.0) * alive;
    // Hi-hats: a different few grains glint white at each hit, and the rest
    // dim by about as much light, so hats sparkle without the picture as a
    // whole brightening (kicks and snares do brighten it).
    vec4 hat = cymState(CYM_HAT);
    float hatEnv = hat.b * exp(-hat.g / 0.07) * alive;
    float picked = step(0.98, hash12(vec2(float(i), hat.a)));
    float glint = hatEnv * picked;
    float hatDim = 1.0 - 0.16 * hatEnv * (1.0 - picked);
    // Kick front and snare: the thrown sand glows hot and pale.
    float hot = clamp(0.9 * front + 0.6 * snare, 0.0, 1.0);
    col = mix(col, mix(palette(0.95), vec3(1.0), 0.4), clamp(0.6 * hot + glint, 0.0, 1.0));
    // Brighter with the music (about 2.5x from intro to drop).
    // (Airborne grains are larger, so dimmer per pixel: hops read as
    // scatter, not as a flash.)
    float b = (0.4 + 0.3 * hot + 1.0 * glint + 0.7 * tapGlow) * hatDim * mix(1.0, 0.45, air) * mix(1.0, 0.75, uSilence) * (1.1 + 1.9 * inten + 0.3 * riser);
    b *= 24000.0 / float(max(uInstanceCount, 4000)) * 0.6 + 0.4;
    vSigma = (0.6 + 0.6 * air + 0.3 * glint) * px;
    vSize = 2.0 * ceil(vSigma * 2.5) + 1.0;
    vColor = col * b;
    gl_PointSize = vSize;
}
