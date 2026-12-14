// Graph curve state, one texel per spectrum bin. Gaussian smoothing across
// neighbouring bins (cheap: 512 texels, not per screen pixel), then smoothing in time: quick to rise, slower to fall,
// so the mountain flows instead of flickering. The high-water mark holds
// briefly and then falls with gravity.

const float HOLD = 0.6;
const float GRAVITY = 1.1;

void main() {
    int i = int(gl_FragCoord.x);
    float x = float(i) / 511.0;
    // Dense Gaussian over neighbouring bins (every bin, so nothing aliases).
    // Wider towards the treble, where the log axis packs in more detail.
    float sigma = mix(0.8, 9.0, p_smoothness) * (0.6 + 0.8 * x);
    int reach = int(ceil(2.5 * sigma));
    float sum = 0.0;
    float norm = 0.0;
    for (int k = -reach; k <= reach; k++) {
        float w = exp(-0.5 * float(k * k) / (sigma * sigma));
        sum += w * texelFetch(uSpectrum, ivec2(clamp(i + k, 0, 511), 0), 0).r;
        norm += w;
    }
    float v = sum / norm * p_sensitivity * (0.85 + 0.5 * x);
    float target = clamp(pow(clamp(v, 0.0, 4.0), 0.8), 0.0, 1.0);

    vec4 prev = texelFetch(curve, ivec2(i, 0), 0);
    float dt = clamp(uDelta, 0.0, 0.1);
    float rate = target > prev.r ? 28.0 : 7.0;
    float level = mix(prev.r, target, 1.0 - exp(-dt * rate));

    float mark = prev.g;
    float hold = prev.b;
    float speed = prev.a;
    if (level >= mark) {
        mark = level;
        hold = HOLD;
        speed = 0.0;
    } else if (hold > 0.0) {
        hold -= dt;
    } else {
        speed += GRAVITY * dt;
        mark = max(mark - speed * dt, level);
    }
    fragColor = vec4(level, mark, hold, speed);
}
