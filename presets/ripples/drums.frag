// Ripples hit tracker: one texel per kind of hit (x = 0 kick, 1 snare,
// 2 hi-hat, 3 note).
// r = hits so far, g = the drum's pulse last frame, b = strength of a hit
// that starts on this frame (0 otherwise). The wave passes read b, so each
// hit is one clean impulse whatever the frame rate.
void main() {
    int i = int(gl_FragCoord.x);
    vec4 prev = texelFetch(drums, ivec2(i, 0), 0);
    float pulse = i == 0 ? uKick : (i == 1 ? uSnare : (i == 2 ? uHat : uNote));
    float count = prev.r;
    float hit = 0.0;
    // A hit is a jump in the pulse (it decays smoothly otherwise).
    if (pulse > prev.g + 0.2) {
        count = mod(count + 1.0, 4096.0);
        hit = pulse;
    }
    if (uFrame < 0.5) {
        count = 0.0;
        hit = 0.0;
    }
    fragColor = vec4(count, pulse, hit, 1.0);
}
