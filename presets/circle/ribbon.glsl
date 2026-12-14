// Shared by the circle's ribbon passes: a closed ribbon around the ring,
// pushed to either side of the curve far enough to leave room for the
// glow. Instance 0 = left (or the mix), 1 = right (stereo only).

out float vAcross;          // signed distance from the centre line, px
out float vX;               // 0..1 around the ring
flat out int vChannel;
flat out float vHalfWidth;  // px
flat out float vGlowR;      // px
flat out float vStrength;   // < 1 when the line is thinner than a pixel

// echoPass: the faint copy drawn into the half-size echo trail, sized
// relative to the ring so the trail looks the same at every output size.
void ribbonMain(bool echoPass) {
    int channel = gl_InstanceID;
    vChannel = channel;
    if (channel == 1 && !p_stereo) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        vAcross = vX = vHalfWidth = vGlowR = vStrength = 0.0;
        return;
    }
    // uVertexCount = 2 * (RING_POINTS + 1): the last pair repeats the first.
    int k = gl_VertexID / 2;
    float side = (gl_VertexID % 2 == 0) ? -1.0 : 1.0;
    float x = float(k) / float(RING_POINTS);

    vec4 g = ringGeom();
    vec2 p = ringPoint(k, channel, g);
    vec2 t = ringPoint(k + 1, channel, g) - ringPoint(k - 1, channel, g);
    t = length(t) > 1e-4 ? normalize(t) : vec2(1.0, 0.0);
    vec2 n = vec2(-t.y, t.x);

    float hw;
    float glowR;
    float strength;
    if (echoPass) {
        float m = min(uResolution.x, uResolution.y);
        hw = 0.0022 * m * (1.0 + 0.3 * uBass);
        glowR = 0.0175 * m;
    } else {
        float s = pxScale();
        hw = 0.5 * p_thickness * (1.0 + 0.3 * uBass) * s;
        glowR = (5.0 + 2.0 * p_thickness) * s;
    }
    // Below ~1 px, keep an anti-aliased 1 px line and dim it instead: the
    // ring keeps its weight relative to the frame at any size.
    strength = min(hw / 0.6, 1.0);
    hw = max(hw, 0.6);
    glowR = max(glowR, 1.0);
    float reach = hw + glowR + 1.5;
    vAcross = side * reach;
    vX = x;
    vHalfWidth = hw;
    vGlowR = glowR;
    vStrength = strength;
    gl_Position = vec4((p + n * side * reach) / uResolution * 2.0 - 1.0, 0.0, 1.0);
}
