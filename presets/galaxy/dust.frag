// Galaxy dust lanes: darken whatever lies behind them (premultiplied black
// with a faint reddish scatter).
void main() {
    vec2 uv = gl_FragCoord.xy / uResolution;
    float dust = texture(gas, uv).a;
    float a = (1.0 - exp(-dust * 1.6)) * 0.85;
    fragColor = vec4(palette(0.2) * 0.08 * a, a);
}
