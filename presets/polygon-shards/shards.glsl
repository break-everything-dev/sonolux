// Polygon Shards: shared transform, projection and facet shading.

const float PS_CAM_Z = 5.0;
const float PS_FOCAL = 2.3;

vec4 psState() {
    return texelFetch(state, ivec2(0, 0), 0);
}

// Rotate v about unit axis k by angle a (Rodrigues).
vec3 psRotate(vec3 v, vec3 k, float a) {
    float c = cos(a);
    float s = sin(a);
    return v * c + cross(k, v) * s + k * dot(k, v) * (1.0 - c);
}

// Whole-scene orientation (slow turn, gentle nod).
vec3 psWorld(vec3 p) {
    vec4 st = psState();
    float yaw = st.b;
    float pitch = 0.25 * sin(st.b * 0.37 + 1.0);
    p.xz = rot(yaw) * p.xz;
    p.yz = rot(pitch) * p.yz;
    return p;
}

// View space (camera at origin looking +z) -> clip position.
vec4 psClip(vec3 v) {
    float z = max(v.z, 0.2);
    vec2 s = v.xy * PS_FOCAL / z;
    return vec4(s.x / uAspect, s.y, 0.0, 1.0);
}

vec2 psPixels(vec3 v) {
    vec4 c = psClip(v);
    return (c.xy * 0.5 + 0.5) * uResolution;
}

// Facet colour (premultiplied light, alpha) for a view-space normal.
vec4 psShade(vec3 n, float h, float sep, float glint) {
    vec3 L = normalize(vec3(-0.5, 0.75, -0.55));
    vec3 V = vec3(0.0, 0.0, -1.0);
    bool front = n.z < 0.0;
    float diff = max(dot(n, L), 0.0);
    float fres = pow(1.0 - abs(n.z), 2.0);
    vec3 H = normalize(L + V);
    float spec = pow(max(dot(n, H), 0.0), 28.0);
    vec3 base = palette(clamp(0.42 + 0.38 * h + 0.08 * uMid, 0.0, 1.0));
    // Unlit sides take a palette tint (not a dark grey), so the glass stays
    // coloured over light wallpapers.
    vec3 col = palette(0.6) * 0.35 + base * 0.75 * diff + palette(0.9) * fres * 0.5
             + vec3(1.0) * (spec * 1.1 + glint);
    float a = front ? 0.42 : 0.14;
    col *= front ? 1.0 : 0.45;
    // Shards glow a little brighter while they are apart.
    col *= 1.0 + 0.35 * sep;
    // On the desktop, dim facets are clearer glass: they tint the wallpaper
    // lightly instead of greying it.
    float light = max(col.r, max(col.g, col.b));
    a *= mix(1.0, clamp(0.3 + 1.4 * light, 0.0, 1.0), uTransparent);
    return vec4(col * a, a);
}
