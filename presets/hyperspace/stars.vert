// Hyperspace stars: one quad per star covering its streak (head = where the
// star is now, tail = where it was a moment ago) plus room for glow.
#include "hyperspace.glsl"

out vec2 vLocal;          // pixels: x along the streak from the tail, y across
flat out float vLen;      // streak length, px
flat out float vHalfW;    // half width, px
flat out float vGlow;     // glow radius, px
flat out vec3 vColor;
flat out float vBright;

void main() {
    int i = gl_InstanceID;
    vec4 st = hsFlight();
    float h0 = hash12(vec2(float(i), 0.3));
    float h1 = hash12(vec2(float(i), 1.7));
    float h2 = hash12(vec2(float(i), 2.9));
    float h3 = hash12(vec2(float(i), 4.1));

    // Lateral position: uniform-ish over a disc, never on the axis itself.
    float ang = h0 * TAU + uMusicTime * 0.015;
    float rad = mix(0.3, 2.4, sqrt(h1));
    vec2 q = vec2(cos(ang), sin(ang)) * rad;
    float z = HS_NEAR + fract(h2 - st.r / HS_DEPTH) * HS_DEPTH;

    float speed = st.g;
    float shutter = 0.035 + 0.05 * st.b * p_warp;
    float zt = min(z + speed * shutter, HS_DEPTH + HS_NEAR);

    vec2 px = uResolution / vec2(2.0 * uAspect, 2.0);   // screen units -> pixels (per axis)
    vec2 headS = hsProject(q, z);
    vec2 tailS = hsProject(q, zt);
    vec2 head = (headS * vec2(1.0 / uAspect, 1.0) * 0.5 + 0.5) * uResolution;
    vec2 tail = (tailS * vec2(1.0 / uAspect, 1.0) * 0.5 + 0.5) * uResolution;

    float pxs = uResolution.y / 540.0;
    float size = (0.6 + 1.4 * h3 * h3);
    float halfW = clamp(size * 1.6 / z, 0.45, 3.5) * pxs * (1.0 + 0.3 * uBass);
    float glowR = (2.0 + 6.0 / z) * pxs;

    vec2 dvec = head - tail;
    float len = length(dvec);
    vec2 dir = len > 1e-3 ? dvec / len : normalize(headS - hsCentre() + 1e-5);

    // Brightness: fade in from the far plane, brighter as stars approach.
    float fadeIn = smoothstep(HS_DEPTH + HS_NEAR, HS_DEPTH * 0.35, z);
    float near = smoothstep(HS_NEAR, HS_NEAR + 0.6, z);
    float b = fadeIn * near * clamp(2.2 / z, 0.15, 1.6) * (0.5 + 0.5 * h3);
    // Treble: some stars twinkle.
    b *= 1.0 + uTreble * 0.6 * sin(uTime * (4.0 + 6.0 * h0) + h1 * 30.0);
    b *= mix(1.0, 0.5, uSilence);
    // On the desktop, faint far stars would pile up into a grey smudge at
    // the vanishing point: fade them out below ~0.15.
    b *= mix(1.0, smoothstep(0.1, 0.2, b), uTransparent);

    // Colour: palette, whiter heads at speed (blue-shift towards the top of the palette).
    float t = mix(0.55, 0.95, h0 * 0.7 + 0.3 * clamp(st.b, 0.0, 1.0)) + 0.06 * uMid;
    vColor = palette(clamp(t, 0.0, 1.0));
    vBright = b;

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
