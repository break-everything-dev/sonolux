// Kaleido Feedback, feedback pass. Last frame's light is turned a little,
// zoomed outwards and folded back through the kaleidoscope's mirrors, then
// faded, so everything drawn into it flies out through a tunnel of its own
// echoes. A light sharpening counters the blur that repeated resampling
// would otherwise build up. Fresh light comes from the beat's shape burst and
// from band-driven satellite shapes (all drawn in folded space, so they
// are mirrored exactly like the tunnel), merged by brightness so stacked
// shapes keep their colour instead of summing to white or mixing to mud.
#include "kaleido.glsl"

void main() {
    float dt = frameScale();
    float n = mirrorCount();
    vec2 p = centered(vUv);

    // --- Carry the tunnel ----------------------------------------------------
    // Mids spin the kaleidoscope; the direction swings slowly with the music.
    float dir = sin(0.09 * uMusicTime * p_speed + 1.0);
    float spin = (0.002 + 0.014 * uMid) * p_speed * dir * dt;
    // Bass drives the zoom, the beat adds an eased punch.
    // Every so often the tunnel slowly reverses and shapes drift back into
    // the centre for a while, which keeps long listens from feeling samey.
    float flowDir = mix(1.0, -0.5, smoothstep(0.55, 0.95, sin(0.037 * uMusicTime * p_speed + 4.0)));
    float zoom = (0.009 + 0.01 * uBass + 0.022 * uBeat) * flowDir * p_speed * mix(1.0, 0.35, uSilence) * dt;
    vec2 q = kaleido(rot(spin) * p * (1.0 - zoom), n);
    vec2 uv = toUv(q);
    vec2 px = 1.0 / uResolution;
    vec3 c0 = texture(tunnel, uv).rgb;
    vec3 blur = 0.25 * (texture(tunnel, uv + vec2(px.x, 0.0)).rgb + texture(tunnel, uv - vec2(px.x, 0.0)).rgb
        + texture(tunnel, uv + vec2(0.0, px.y)).rgb + texture(tunnel, uv - vec2(0.0, px.y)).rgb);
    // Less sharpening near the centre, where all the mirror seams meet.
    float sharpen = 0.3 * smoothstep(0.05, 0.4, length(p));
    vec3 prev = max(c0 + sharpen * (c0 - blur), 0.0);
    // Longer echoes in quiet passages (so the tunnel fills), shorter when
    // the music is loud (so the drop does not pile up).
    float halfLife = mix(0.1, 0.9, p_trails * p_trails) * mix(1.6, 0.75, uEnergy);
    prev *= exp2(-uDelta / halfLife);
    // Each echo generation turns its hue a little (rotation about the grey
    // axis), so the tunnel shows bands of colour rather than mixtures.
    float ha = 0.012 * dt;
    vec3 k = vec3(0.57735);
    prev = max(prev * cos(ha) + cross(k, prev) * sin(ha) + k * dot(k, prev) * (1.0 - cos(ha)), 0.0);

    // --- Fresh light ---------------------------------------------------------
    vec2 f = kaleido(p, n);
    float w = max(0.005, 1.4 / uResolution.y);
    vec3 light = max(burst(f, w, 1.0), satellites(f, w));
    vec3 base = basePattern(f, w) * mix(1.0, 0.6, uSilence);
    light = luma(base) > luma(light) ? base : light;

    // Merge by brightness, not per channel: a per-channel max of two hues
    // (say yellow over violet) is a pale mixture, which built the olive and
    // khaki of loud passages. The brighter layer keeps its own colour.
    float sel = smoothstep(-0.04, 0.04, luma(light) - luma(prev));
    vec3 col = clamp(mix(prev, light, sel), 0.0, 6.0);
    fragColor = vec4(col, 1.0);
}
