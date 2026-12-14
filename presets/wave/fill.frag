// Wave fill: palette-tinted light that fades out towards the bottom.
#include "wave.glsl"

in float vT;
in float vX;
flat in int vChannel;

void main() {
    float a = 0.22 * pow(vT, 2.2) * (p_stereo ? 0.6 : 1.0) * mix(1.0, 0.4, uSilence);
    vec3 col = palette(lineHue(vX, vChannel) - 0.1);
    fragColor = vec4(col * a, a);
}
