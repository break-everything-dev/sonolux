// Sonolux shader library (MIT). The engine includes this file automatically
// after the prelude in every stage, so presets never #include it themselves.
//
// Written for Sonolux, except for the short helpers marked "after ..." below,
// which follow code their authors publish under the MIT licence (notices in
// THIRD_PARTY.md). Stage-specific helpers are guarded by SONOLUX_FRAGMENT /
// SONOLUX_VERTEX (defined by the prelude).

const float PI = 3.14159265358979;
const float TAU = 6.28318530717959;

// ---------------------------------------------------------------------------
// Audio
// ---------------------------------------------------------------------------

// Texel-centre coordinate for x in 0..1 across a texture of `n` texels, so
// x = 0 and x = 1 hit the first and last bin exactly.
float sl_texelCoord(float x, float n) {
    return (clamp(x, 0.0, 1.0) * (n - 1.0) + 0.5) / n;
}

// Mono magnitude at log-frequency x (0 = bass .. 1 = treble), 0..1.
float spectrum(float x) { return texture(uSpectrum, vec2(sl_texelCoord(x, 512.0), 0.5)).r; }
// Left-channel magnitude.
float spectrumL(float x) { return texture(uSpectrum, vec2(sl_texelCoord(x, 512.0), 0.5)).g; }
// Right-channel magnitude.
float spectrumR(float x) { return texture(uSpectrum, vec2(sl_texelCoord(x, 512.0), 0.5)).b; }
// Falling peak-hold cap.
float peak(float x) { return texture(uSpectrum, vec2(sl_texelCoord(x, 512.0), 0.5)).a; }

// Average over [x0, x1] (any order) of one channel of uSpectrum, picked by
// `mask` (mono, left or right). Up to 16 filtered taps, so wide ranges cost
// more than narrow ones.
float sl_band(float x0, float x1, vec4 mask) {
    float a = clamp(min(x0, x1), 0.0, 1.0);
    float b = clamp(max(x0, x1), 0.0, 1.0);
    int n = int(clamp(ceil((b - a) * 512.0 / 4.0), 1.0, 16.0));
    float sum = 0.0;
    for (int i = 0; i < n; i++) {
        float x = mix(a, b, (float(i) + 0.5) / float(n));
        sum += dot(texture(uSpectrum, vec2(sl_texelCoord(x, 512.0), 0.5)), mask);
    }
    return sum / float(n);
}
// Average mono magnitude over [x0, x1].
float band(float x0, float x1) { return sl_band(x0, x1, vec4(1.0, 0.0, 0.0, 0.0)); }
// The same for the left and the right channel alone.
float bandL(float x0, float x1) { return sl_band(x0, x1, vec4(0.0, 1.0, 0.0, 0.0)); }
float bandR(float x0, float x1) { return sl_band(x0, x1, vec4(0.0, 0.0, 1.0, 0.0)); }

// Where log-frequency x sits between the speakers: -1 left .. 1 right, near 0
// when centred or quiet. Compares display levels (roughly decibels), so a
// partly panned sound reads smaller than its pan position; for the overall
// position of the music use uBalance.
float balanceAt(float x) {
    vec2 lr = texture(uSpectrum, vec2(sl_texelCoord(x, 512.0), 0.5)).gb;
    return (lr.y - lr.x) / max(lr.x + lr.y, 0.05);
}

// Waveform samples, x in 0..1 across the buffer, values -1..1.
float waveL(float x) { return texture(uWaveform, vec2(sl_texelCoord(x, 1024.0), 0.5)).r; }
float waveR(float x) { return texture(uWaveform, vec2(sl_texelCoord(x, 1024.0), 0.5)).g; }
float wave(float x) {
    vec2 s = texture(uWaveform, vec2(sl_texelCoord(x, 1024.0), 0.5)).rg;
    return 0.5 * (s.r + s.g);
}
// High-passed waveform (roughly above 250 Hz): the same trace without the
// bass, which otherwise pushes a waveform display off-centre. Quieter than
// the full waveform; scale it up to taste.
float waveHL(float x) { return texture(uWaveform, vec2(sl_texelCoord(x, 1024.0), 0.5)).b; }
float waveHR(float x) { return texture(uWaveform, vec2(sl_texelCoord(x, 1024.0), 0.5)).a; }
float waveH(float x) {
    vec2 s = texture(uWaveform, vec2(sl_texelCoord(x, 1024.0), 0.5)).ba;
    return 0.5 * (s.x + s.y);
}

// Spectrum history (spectrogram): age 0 = now .. 1 = oldest row (~4 s).
float history(float x, float age) {
    float y = uHistoryHead - clamp(age, 0.0, 1.0) * (255.0 / 256.0);
    return texture(uHistory, vec2(sl_texelCoord(x, 512.0), fract(y))).r;
}

// ---------------------------------------------------------------------------
// Colour
// ---------------------------------------------------------------------------

// Current palette gradient. t in 0..1 is used as is (1.0 is the last colour);
// values outside 0..1 wrap with fract().
vec3 palette(float t) {
    float u = (t >= 0.0 && t <= 1.0) ? t : fract(t);
    return texture(uPalette, vec2(sl_texelCoord(u, 256.0), 0.5)).rgb;
}

// After Inigo Quilez, "HSV2RGB" (MIT).
vec3 hsv2rgb(vec3 c) {
    vec3 k = clamp(abs(mod(c.x * 6.0 + vec3(0.0, 4.0, 2.0), 6.0) - 3.0) - 1.0, 0.0, 1.0);
    return c.z * mix(vec3(1.0), k, c.y);
}

vec3 rgb2hsv(vec3 c) {
    float hi = max(c.r, max(c.g, c.b));
    float lo = min(c.r, min(c.g, c.b));
    float d = hi - lo;
    float h = 0.0;
    if (d > 1e-6) {
        if (hi == c.r) {
            h = mod((c.g - c.b) / d, 6.0);
        } else if (hi == c.g) {
            h = (c.b - c.r) / d + 2.0;
        } else {
            h = (c.r - c.g) / d + 4.0;
        }
        h /= 6.0;
    }
    return vec3(h, hi > 1e-6 ? d / hi : 0.0, hi);
}

// Procedural cosine gradient: a + b * cos(TAU * (c * t + d)).
// After Inigo Quilez, "palettes" (MIT).
vec3 cosPalette(float t, vec3 a, vec3 b, vec3 c, vec3 d) {
    return a + b * cos(TAU * (c * t + d));
}

// Relative luminance of a display colour (Rec. 709 weights).
float luma(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }

// Filmic tone curve for HDR values (fitted ACES approximation). Maps 0..inf
// to 0..1 with a gentle toe and shoulder.
// Curve fit after Krzysztof Narkowicz's ACES filmic approximation (2016).
vec3 tonemap(vec3 hdr) {
    vec3 x = max(hdr, 0.0) * 0.6;
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

// ---------------------------------------------------------------------------
// Maths
// ---------------------------------------------------------------------------

// Rotation by angle a (radians, counter-clockwise): p = rot(a) * p.
mat2 rot(float a) {
    float c = cos(a);
    float s = sin(a);
    return mat2(c, s, -s, c);
}

float remap(float x, float a, float b, float c, float d) {
    return c + (d - c) * (x - a) / (b - a);
}

float saturate(float x) { return clamp(x, 0.0, 1.0); }
vec3 saturate(vec3 x) { return clamp(x, 0.0, 1.0); }

float easeOutCubic(float x) {
    float t = 1.0 - clamp(x, 0.0, 1.0);
    return 1.0 - t * t * t;
}

float easeInOutCubic(float x) {
    float t = clamp(x, 0.0, 1.0);
    return t < 0.5 ? 4.0 * t * t * t : 1.0 - pow(-2.0 * t + 2.0, 3.0) * 0.5;
}

// Centred coordinates: x in -aspect..aspect, y in -1..1, origin at the
// centre, y up. `uv` is a 0..1 coordinate across the current target.
vec2 centered(vec2 uv) {
    return (uv * 2.0 - 1.0) * vec2(uAspect, 1.0);
}

#ifdef SONOLUX_FRAGMENT
vec2 centered() {
    return (2.0 * gl_FragCoord.xy - uResolution) / uResolution.y;
}

// Anti-aliased step for signed distances: 1 inside (d < 0), 0 outside, with a
// one-pixel soft edge based on screen-space derivatives.
float aaFill(float d) {
    float w = max(fwidth(d), 1e-5);
    return clamp(0.5 - d / w, 0.0, 1.0);
}

// Anti-aliased smoothstep-like edge at `edge`.
float aastep(float edge, float x) {
    float w = max(fwidth(x), 1e-5) * 0.7;
    return smoothstep(edge - w, edge + w, x);
}
#endif

// ---------------------------------------------------------------------------
// Hashes (integer PCG-style mixing; stable across GPUs)
// ---------------------------------------------------------------------------

// After pcg3d by Mark Jarzynski and Marc Olano (MIT), from "Hash Functions for
// GPU Rendering" (JCGT 2020).
uvec3 sl_pcg3(uvec3 v) {
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> 16u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return v;
}

float sl_u2f(uint h) { return float(h >> 8u) * (1.0 / 16777216.0); }

// Hashes return uniformly distributed values in 0..1.
float hash11(float p) { return sl_u2f(sl_pcg3(uvec3(floatBitsToUint(p), 0x9e3779b9u, 0x85ebca6bu)).x); }
float hash12(vec2 p) { return sl_u2f(sl_pcg3(uvec3(floatBitsToUint(p), 0x27d4eb2fu)).x); }
vec2 hash22(vec2 p) {
    uvec3 h = sl_pcg3(uvec3(floatBitsToUint(p), 0x165667b1u));
    return vec2(sl_u2f(h.x), sl_u2f(h.y));
}
vec3 hash33(vec3 p) {
    uvec3 h = sl_pcg3(floatBitsToUint(p));
    return vec3(sl_u2f(h.x), sl_u2f(h.y), sl_u2f(h.z));
}

// Lattice hashes (integer cells, negative coordinates are fine).
uvec3 sl_cell2(vec2 i) { return sl_pcg3(uvec3(uvec2(ivec2(i)), 0x5bd1e995u)); }
uvec3 sl_cell3(vec3 i) { return sl_pcg3(uvec3(ivec3(i))); }

// ---------------------------------------------------------------------------
// Gradient noise
// ---------------------------------------------------------------------------

vec2 sl_grad2(vec2 cell) {
    float a = sl_u2f(sl_cell2(cell).x) * TAU;
    return vec2(cos(a), sin(a));
}

vec3 sl_grad3(vec3 cell) {
    uvec3 h = sl_cell3(cell);
    // Uniform direction on the sphere from two hashed values.
    float z = sl_u2f(h.x) * 2.0 - 1.0;
    float a = sl_u2f(h.y) * TAU;
    float r = sqrt(max(1.0 - z * z, 0.0));
    return vec3(r * cos(a), r * sin(a), z);
}

// Value and analytic gradient of 2D gradient noise: (n, dn/dx, dn/dy).
// n is roughly in -1..1.
vec3 noiseGrad(vec2 p) {
    vec2 i = floor(p);
    vec2 f = p - i;
    vec2 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    vec2 du = 30.0 * f * f * (f * (f - 2.0) + 1.0);

    vec2 ga = sl_grad2(i);
    vec2 gb = sl_grad2(i + vec2(1.0, 0.0));
    vec2 gc = sl_grad2(i + vec2(0.0, 1.0));
    vec2 gd = sl_grad2(i + vec2(1.0, 1.0));

    float va = dot(ga, f);
    float vb = dot(gb, f - vec2(1.0, 0.0));
    float vc = dot(gc, f - vec2(0.0, 1.0));
    float vd = dot(gd, f - vec2(1.0, 1.0));

    float k = va - vb - vc + vd;
    float n = va + u.x * (vb - va) + u.y * (vc - va) + u.x * u.y * k;
    vec2 d = ga + u.x * (gb - ga) + u.y * (gc - ga) + u.x * u.y * (ga - gb - gc + gd)
        + du * (u.yx * k + vec2(vb, vc) - va);
    // Unit gradients peak at ~0.707; scale to use the -1..1 range.
    return vec3(n, d) * 1.4142;
}

float noise(vec2 p) { return noiseGrad(p).x; }

float noise(vec3 p) {
    vec3 i = floor(p);
    vec3 f = p - i;
    vec3 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);

    float n000 = dot(sl_grad3(i), f);
    float n100 = dot(sl_grad3(i + vec3(1.0, 0.0, 0.0)), f - vec3(1.0, 0.0, 0.0));
    float n010 = dot(sl_grad3(i + vec3(0.0, 1.0, 0.0)), f - vec3(0.0, 1.0, 0.0));
    float n110 = dot(sl_grad3(i + vec3(1.0, 1.0, 0.0)), f - vec3(1.0, 1.0, 0.0));
    float n001 = dot(sl_grad3(i + vec3(0.0, 0.0, 1.0)), f - vec3(0.0, 0.0, 1.0));
    float n101 = dot(sl_grad3(i + vec3(1.0, 0.0, 1.0)), f - vec3(1.0, 0.0, 1.0));
    float n011 = dot(sl_grad3(i + vec3(0.0, 1.0, 1.0)), f - vec3(0.0, 1.0, 1.0));
    float n111 = dot(sl_grad3(i + vec3(1.0, 1.0, 1.0)), f - vec3(1.0, 1.0, 1.0));

    float x00 = mix(n000, n100, u.x);
    float x10 = mix(n010, n110, u.x);
    float x01 = mix(n001, n101, u.x);
    float x11 = mix(n011, n111, u.x);
    // Unit gradients peak at ~0.866 in 3D.
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z) * 1.1547;
}

// Fractal Brownian motion: `octaves` (1..10) layers of noise, each twice the
// frequency and half the amplitude, rotated to hide lattice artefacts.
// Normalised to roughly -1..1. The rotation matrices (here and in the 3D
// version) are the ones Inigo Quilez uses in his fbm examples (MIT).
float fbm(vec2 p, int octaves) {
    const mat2 m = mat2(1.6, 1.2, -1.2, 1.6); // rotation * 2
    float sum = 0.0;
    float amp = 0.5;
    float norm = 0.0;
    int n = clamp(octaves, 1, 10);
    for (int i = 0; i < n; i++) {
        sum += amp * noise(p);
        norm += amp;
        p = m * p + vec2(17.1, 3.7);
        amp *= 0.5;
    }
    return sum / norm;
}

float fbm(vec3 p, int octaves) {
    const mat3 m = mat3(0.00, 1.60, 1.20, -1.60, 0.72, -0.96, -1.20, -0.96, 1.28);
    float sum = 0.0;
    float amp = 0.5;
    float norm = 0.0;
    int n = clamp(octaves, 1, 10);
    for (int i = 0; i < n; i++) {
        sum += amp * noise(p);
        norm += amp;
        p = m * p + vec3(17.1, 3.7, 9.2);
        amp *= 0.5;
    }
    return sum / norm;
}

// Divergence-free 2D flow (the curl of a noise potential). Magnitude is
// roughly 0..3; normalise if you need unit speed.
vec2 curl(vec2 p) {
    vec2 g = noiseGrad(p).yz;
    return vec2(g.y, -g.x);
}

// ---------------------------------------------------------------------------
// Signed distance functions (negative inside), after Inigo Quilez's articles
// "2D distance functions" and "smooth minimum" (MIT)
// ---------------------------------------------------------------------------

float sdCircle(vec2 p, float r) { return length(p) - r; }

float sdBox(vec2 p, vec2 b) {
    vec2 d = abs(p) - b;
    return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0);
}

// Box with rounded corners of radius r (b is the full half-size).
float sdRoundBox(vec2 p, vec2 b, float r) {
    return sdBox(p, b - vec2(r)) - r;
}

float sdSegment(vec2 p, vec2 a, vec2 b) {
    vec2 pa = p - a;
    vec2 ba = b - a;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-12), 0.0, 1.0);
    return length(pa - ba * h);
}

// Polynomial smooth minimum with blend radius k.
float smin(float a, float b, float k) {
    float h = max(k - abs(a - b), 0.0) / max(k, 1e-6);
    return min(a, b) - h * h * k * 0.25;
}

// Soft glow falloff for a distance d >= 0 with radius r: 1 at d = 0.
float glowFalloff(float d, float r) {
    float x = max(d, 0.0) / max(r, 1e-6);
    return 1.0 / (1.0 + x * x);
}
