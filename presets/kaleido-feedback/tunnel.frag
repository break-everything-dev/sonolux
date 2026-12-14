// Kaleido Feedback, feedback pass. Last frame's light is turned a little,
// zoomed outwards and folded back through the kaleidoscope's mirrors, then
// faded, so everything drawn into it flies out through a tunnel of its own
// echoes. A light sharpening counters the blur that repeated resampling
// would otherwise build up. Fresh light comes from the beat's shape burst and
// from band-driven satellite shapes (all drawn in folded space, so they
// are mirrored exactly like the tunnel), merged with `max` so stacked shapes
// keep their colour instead of summing to white.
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
    float zoom = (0.006 + 0.012 * uBass + 0.022 * uBeat) * flowDir * p_speed * mix(1.0, 0.35, uSilence) * dt;
    vec2 q = kaleido(rot(spin) * p * (1.0 - zoom), n);
    vec2 uv = toUv(q);
    vec2 px = 1.0 / uResolution;
    vec3 c0 = texture(tunnel, uv).rgb;
    vec3 blur = 0.25 * (texture(tunnel, uv + vec2(px.x, 0.0)).rgb + texture(tunnel, uv - vec2(px.x, 0.0)).rgb
        + texture(tunnel, uv + vec2(0.0, px.y)).rgb + texture(tunnel, uv - vec2(0.0, px.y)).rgb);
    // Less sharpening near the centre, where all the mirror seams meet.
    float sharpen = 0.3 * smoothstep(0.05, 0.4, length(p));
    vec3 prev = max(c0 + sharpen * (c0 - blur), 0.0);
    float halfLife = mix(0.1, 0.9, p_trails * p_trails);
    prev *= exp2(-uDelta / halfLife);

    // --- Fresh light ---------------------------------------------------------
    vec2 f = kaleido(p, n);
    float w = max(0.005, 1.4 / uResolution.y);
    vec3 light = max(burst(f, w, 1.0), satellites(f, w));

    vec3 col = clamp(max(prev, light), 0.0, 6.0);
    fragColor = vec4(col, 1.0);
}
