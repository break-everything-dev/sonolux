// Edge Current, pass 2: a thin wire round the frame with sparks running
// along it. Each spark is a bright head with a tail that stretches with the
// speed; the wire jitters with the treble and glows with its side's speaker.
// Pixels beyond the glow return at once.
#include "edge.glsl"

void main() {
    vec2 res = uOutputResolution;
    vec2 px = gl_FragCoord.xy;
    float k = res.y / 1080.0;
    float inset = p_inset * min(res.x, res.y);
    float crackle = (3.0 + 9.0 * p_crackle) * k;
    float glowR = (4.0 + 8.0 * p_glow) * k;
    vec4 e = edgeNearest(px, res);
    if (e.x > inset + crackle + glowR * 4.0) {
        fragColor = vec4(0.0);
        return;
    }

    vec4 st = texelFetch(flow, ivec2(0, 0), 0);
    float perimeter = edgePerimeter(res);
    float s = e.y * perimeter;
    float alive = 1.0 - uSilence;

    // The wire: jittered sideways by smooth noise that the treble and
    // onsets stir up.
    float stir = clamp(0.12 + 1.1 * uTreble + 0.7 * uOnset, 0.0, 1.5) * p_crackle;
    float jitter = (0.7 * noise(vec2(s / (26.0 * k), uTime * 7.0))
        + 0.3 * noise(vec2(s / (8.0 * k), uTime * 19.0))) * crackle * stir;
    float d = abs(e.x - inset - jitter);
    float hw = 0.5 * p_thickness * k;
    float core = 1.0 - smoothstep(hw - 0.5, hw + 0.75, d);
    float glow = exp(-d / glowR) * p_glow;

    // Sparks: heads with tails behind them, evenly spaced round the frame.
    int n = clamp(p_packets, 1, 16);
    float tail = (60.0 + 260.0 * clamp(uMusicRate / 3.0, 0.0, 1.0)) * k;
    float spark = 0.0;
    float head = 0.0;
    for (int i = 0; i < 16; i++) {
        if (i >= n) {
            break;
        }
        float h = fract(st.r + float(i) / float(n));
        float behind = fract(h - e.y) * perimeter;   // pixels behind this head
        if (behind > 0.5 * perimeter) {
            behind -= perimeter;                     // ahead of it instead
        }
        float hd = exp(-behind * behind / (2.0 * 36.0 * k * k));
        head = max(head, hd);
        spark += hd + (behind > 0.0 ? exp(-behind / tail) * 0.7 : 0.0);
    }

    // Brightness: a faint live wire, the sparks, the surge, the side's speaker.
    float x = clamp(px.x / res.x, 0.0, 1.0);
    float side = p_stereo ? mix(uEnergyL, uEnergyR, smoothstep(0.0, 1.0, x)) : uEnergy;
    float level = (0.16 + 0.35 * side + spark * (0.6 + 0.6 * side) + 0.6 * st.g) * alive;
    float a = clamp((core + 0.5 * glow) * level, 0.0, 1.0);

    vec3 c = palette(e.y * 0.9 + 0.02 * uTime);
    c /= max(max(c.r, max(c.g, c.b)), 0.2);
    c = mix(c, vec3(1.0), 0.6 * head * core);        // white-hot heads
    fragColor = vec4(c * a, a);
}
