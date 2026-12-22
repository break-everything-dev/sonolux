// Hyperspace stars: one quad per star covering its streak (head = where the
// star is now, tail = where it was a moment ago) plus room for glow.
//
// What the music does to the stars: each kick lurches the flight forward
// and stretches every star into a light-speed streak towards the vanishing
// point for a moment; each snare twists the field (one way, then the
// other), sweeping the streaks round into a pinwheel, and lights a scatter
// of stars in the palette's hot colour; hi-hats make a few stars glint. A
// riser stretches the streaks further and further, whitens their heads and
// makes the field glitter as it builds, until the drop's first kick makes
// the jump. After a riser the streaks run longer, paler and in a gentle
// spiral for a while.
#include "hyperspace.glsl"

out vec2 vLocal;          // pixels: x along the streak from the tail, y across
flat out float vLen;      // streak length, px
flat out float vHalfW;    // half width, px
flat out float vGlow;     // glow radius, px
flat out vec3 vColor;
flat out float vBright;
flat out float vBody;     // brightness of the streak's body relative to its head

void main() {
    int i = gl_InstanceID;
    vec4 st = hsFlight();
    vec4 mo = hsState(S_MOTION);
    vec4 kick = hsState(S_KICK);
    vec4 snare = hsState(S_SNARE);
    vec4 hat = hsState(S_HAT);
    float build = mo.y;
    float open = mo.z;
    float h0 = hash12(vec2(float(i), 0.3));
    float h1 = hash12(vec2(float(i), 1.7));
    float h2 = hash12(vec2(float(i), 2.9));
    float h3 = hash12(vec2(float(i), 4.1));

    // Snare: the field twists; streak tails lag behind round the axis, so
    // for a moment the streaks sweep into a pinwheel. After a riser the
    // flight corkscrews for a while, so the streaks keep a gentle spiral.
    float sDir = mod(snare.a, 2.0) < 0.5 ? 1.0 : -1.0;
    float tilt = sDir * 0.6 * hsHit(snare, 0.12) + 0.12 * open;

    // Lateral position: uniform-ish over a disc, never on the axis itself.
    float ang = h0 * TAU + st.w;
    float rad = mix(0.3, 2.4, sqrt(h1));
    vec2 q = vec2(cos(ang), sin(ang)) * rad;
    vec2 qTail = vec2(cos(ang - tilt), sin(ang - tilt)) * rad;
    float z = HS_NEAR + fract(h2 - st.x / HS_DEPTH) * HS_DEPTH;

    // Streak: where the star was a shutter ago, stretched towards the
    // vanishing point by the kick's warp and a riser's build-up.
    float speed = st.y;
    float stretch = hsWarp(kick, mo) + p_warp * (1.5 * build + 0.4 * build * build + 0.15 * st.z + 0.25 * open);
    float zt = min((z + speed * 0.035) * (1.0 + stretch), HS_DEPTH + HS_NEAR);

    vec2 headS = hsProject(q, z);
    vec2 tailS = hsProject(qTail, zt);
    vec2 head = (headS * vec2(1.0 / uAspect, 1.0) * 0.5 + 0.5) * uResolution;
    vec2 tail = (tailS * vec2(1.0 / uAspect, 1.0) * 0.5 + 0.5) * uResolution;

    // Snare sparks and hi-hat glints: a different few stars on each hit.
    float sAmp = hsHit(snare, 0.2) * step(0.8, hash12(vec2(float(i), snare.a + 17.0)));
    float hAmp = hsHit(hat, 0.07) * step(0.93, hash12(vec2(float(i), hat.a + 101.0)));
    // A riser's hiss glitters through the field: more stars twinkle, and
    // brighter, as it builds.
    float twinkle = pow(0.5 + 0.5 * sin(uTime * (8.0 + 8.0 * h1) + h2 * TAU), 12.0);
    hAmp = max(hAmp, build * smoothstep(0.2, 0.5, build) * twinkle * step(fract(h3 * 7.31), 0.45 * build));

    float pxs = uResolution.y / 540.0;
    float size = (0.6 + 1.4 * h3 * h3);
    float halfW = clamp(size * 1.6 / z, 0.45, 3.5) * pxs * (1.0 + 0.3 * uBass + 0.6 * sAmp + 0.8 * hAmp);
    float glowR = (2.0 + 6.0 / z) * pxs * (1.0 + 0.8 * sAmp + 1.2 * hAmp);

    vec2 dvec = head - tail;
    float len = length(dvec);
    vec2 dir = len > 1e-3 ? dvec / len : normalize(headS - hsCentre() + 1e-5);

    // Brightness: fade in from the far plane (a riser brings the far stars
    // in sooner), brighter as stars approach.
    float fadeIn = smoothstep(HS_DEPTH + HS_NEAR, HS_DEPTH * mix(0.35, 0.2, max(build, open)), z);
    float near = smoothstep(HS_NEAR, HS_NEAR + 0.6, z);
    float b = fadeIn * near * clamp(2.2 / z, 0.15, 1.6) * (0.5 + 0.5 * h3);
    b *= 1.0 + 1.2 * sAmp + 2.5 * hAmp + 0.35 * build;
    b *= mix(1.0, 0.5, uSilence);
    // On the desktop, faint far stars would pile up into a grey smudge at
    // the vanishing point: fade them out below ~0.15.
    b *= mix(1.0, smoothstep(0.1, 0.2, b), uTransparent);

    // Colour: palette, a little higher after a riser; heads whiten as a
    // riser builds. Snare sparks take the hot end of the palette and hi-hat
    // glints go white.
    float t = mix(0.55, 0.95, h0 * 0.7 + 0.3 * build) + 0.06 * uMid + 0.12 * open;
    vec3 c = palette(clamp(t, 0.0, 1.0));
    c = mix(c, mix(palette(1.0), vec3(1.0), 0.3), clamp(sAmp * 1.5, 0.0, 1.0));
    c = mix(c, vec3(1.0), clamp(hAmp * 1.5, 0.0, 0.8));
    vColor = c;
    vBright = b;
    // A stretched star spreads its light along the streak rather than
    // gaining light: the head stays bright, the body dims as it lengthens,
    // so a kick reshapes the field without flashing it.
    vBody = 1.0 / (1.0 + 0.6 * stretch);

    // Quad corners as a strip: (0,0) (1,0) (0,1) (1,1).
    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    float m = halfW + glowR + 1.0;
    vec2 local = vec2(mix(-m, len + m, corner.x), mix(-m, m, corner.y));
    vec2 n = vec2(-dir.y, dir.x);
    vec2 p = tail + dir * local.x + n * local.y;

    vLocal = local;
    vLen = len;
    vHalfW = halfW;
    vGlow = glowR;
    // Stars too dim to see collapse to nothing.
    gl_Position = b > 0.003 ? vec4(p / uResolution * 2.0 - 1.0, 0.0, 1.0) : vec4(2.0, 2.0, 2.0, 1.0);
}
