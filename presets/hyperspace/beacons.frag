// Hyperspace beacon: a hot round core with a soft halo, four thin rays and
// a ring that spreads out as the key is struck, so a note's star stands
// apart from the streaking field.
in vec2 vLocal;
flat in float vSize;
flat in float vRay;
flat in vec3 vColor;
flat in float vBright;
flat in float vAge;

void main() {
    vec2 a = abs(vLocal);
    float d = length(vLocal);
    float core = exp(-d * d / (vSize * vSize));
    float halo = glowFalloff(d, vSize * 1.5) * 0.4;
    // Rays along the axes, thin and fading with distance.
    float rays = exp(-a.y / 1.0) * exp(-a.x / (0.3 * vRay)) + exp(-a.x / 1.0) * exp(-a.y / (0.3 * vRay));
    // The strike: a thin ring spreading from the core over ~0.3 s.
    float ringR = vSize * (1.0 + 5.0 * (1.0 - exp(-vAge / 0.1)));
    float ring = exp(-pow((d - ringR) / (0.25 * vSize), 2.0)) * exp(-vAge / 0.12) * 0.8;
    vec3 rgb = (mix(vColor, vec3(1.0), 0.5 * core) * core + vColor * (halo + rays + ring)) * vBright;
    float alpha = clamp(max(rgb.r, max(rgb.g, rgb.b)), 0.0, 1.0);
    fragColor = vec4(min(rgb, vec3(alpha)), alpha);
}
