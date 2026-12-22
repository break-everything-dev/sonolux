// Hyperspace streak: anti-aliased capsule with a hot head, a tail that fades
// out, a soft glow, and a faint dark rim so it reads over bright wallpapers.
in vec2 vLocal;
flat in float vLen;
flat in float vHalfW;
flat in float vGlow;
flat in vec3 vColor;
flat in float vBright;
flat in float vBody;

void main() {
    float x = clamp(vLocal.x, 0.0, vLen);
    float d = length(vLocal - vec2(x, 0.0));
    float along = vLen > 0.5 ? x / vLen : 1.0;       // 0 = tail, 1 = head
    float tailFade = mix(0.08, 1.0, pow(along, 1.6));

    // Thin streaks: keep energy roughly constant when the width is sub-pixel.
    float w = max(vHalfW, 0.5);
    float core = clamp(w - d + 0.5, 0.0, 1.0) * min(vHalfW / 0.5, 1.0);
    float glow = glowFalloff(max(d - w, 0.0), vGlow * 0.35) * smoothstep(vGlow + w, w, d) * 0.35;

    vec3 hot = mix(vColor, vec3(1.0), 0.55 * smoothstep(0.7, 1.0, along));
    float headMask = exp(-(vLen - x) / (6.0 + 2.0 * vHalfW));
    float k = vBright * tailFade * mix(vBody, 1.0, headMask);
    vec3 rgb = (hot * core + vColor * glow) * k;
    // Alpha follows the light (a star is light, not paint), so dim stars and
    // glows add a glint rather than a grey film over light wallpapers.
    float a = clamp(max(rgb.r, max(rgb.g, rgb.b)), 0.0, 1.0);
    // A whisper of shadow round bright streaks only keeps them legible on
    // light desktops.
    float shade = uTransparent > 0.5 ? smoothstep(w + 2.5, w, d) * 0.25 * smoothstep(0.5, 1.2, k) : 0.0;
    a = max(a, shade);
    fragColor = vec4(min(rgb, vec3(a)), a);
}
