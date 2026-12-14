// Orbits: the whole orrery in one pass, composited back to front:
// orbital plane (orbit circles, trails, beat ripple), planets behind the
// sun, the sun, planets in front. Output is premultiplied; with a
// transparent surface the background stays at alpha 0.
#include "orbits.glsl"

// Premultiplied "over".
vec4 over(vec4 top, vec4 under) {
    return top + under * (1.0 - top.a);
}

// Shaded planet k as a premultiplied colour at screen point s.
vec4 planet(int k, vec2 s, vec3 v, vec2 ps, float rad, vec3 sunV, float level) {
    vec2 d = s - ps;
    float dist = length(d);
    float px = 2.0 / uResolution.y;
    if (dist > rad * 4.0 + 4.0 * px) {
        return vec4(0.0);   // beyond halo and rim: most pixels stop here
    }
    float cover = clamp((rad - dist) / px + 0.5, 0.0, 1.0);
    // Faint dark rim just outside the disc keeps it readable on bright desktops.
    float rim = smoothstep(rad + 2.0 * px, rad, dist) * 0.15;
    // Soft halo that swells with the planet's band.
    float halo = glowFalloff(max(dist - rad, 0.0), rad * 0.6) * smoothstep(rad * 4.0, rad, dist) * (0.08 + 0.45 * level);
    if (cover <= 0.0) {
        vec3 hc = palette(0.8) * halo;
        return vec4(hc, max(halo * 0.7, rim * uTransparent));
    }
    vec2 q = d / rad;
    float zz = sqrt(max(1.0 - dot(q, q), 0.0));
    vec3 n = vec3(q, -zz);                     // view space, z away from camera
    vec3 L = normalize(sunV - v);
    float lit = dot(n, L);
    float day = smoothstep(-0.15, 0.25, lit);
    vec3 albedo = palette(orbHue(k));
    // Soft banding on the giants.
    if (k >= 5) {
        albedo *= 0.85 + 0.15 * sin(q.y * 14.0 + float(k));
    }
    // Sunlight plus a soft fill from the viewer, so night sides read as
    // dusky globes rather than holes.
    float fill = 0.3 + 0.18 * zz;
    vec3 col = albedo * (fill + 1.0 * day * max(lit, 0.0) + 0.2 * day);
    // Emissive atmosphere rim all round (brighter on the lit side and with
    // the band): the disc's outline glows even on the night side.
    float fres = pow(1.0 - zz, 2.5);
    col += mix(albedo, palette(0.9), 0.5) * fres * (0.35 + 0.5 * day) * (0.6 + 0.8 * level);
    // On the desktop the planet's alpha follows its light: the night side
    // lets the wallpaper through instead of making a black dot.
    float light = max(col.r, max(col.g, col.b));
    float a = cover * mix(1.0, clamp(light * light * 2.2, 0.0, 1.0), uTransparent);
    return vec4(min(col, vec3(1.0)) * a, a);
}

void main() {
    vec2 s = centered();
    float px = 2.0 / uResolution.y;
    float alive = 1.0 - 0.5 * uSilence;
    float since = orbState(0).a;

    // ---- Orbital plane ----
    vec2 g = orbPlane(s);
    float rho = length(g);
    float phi = atan(g.y, g.x);
    float fw = max(fwidth(rho), 1e-5);          // plane units per pixel (radially)
    vec3 planeCol = vec3(0.0);
    float planeA = 0.0;

    // Beat ripple: a faint ring that runs out across the plane.
    float R = since * 1.3;
    float ripple = exp(-pow((rho - R) / 0.045, 2.0)) * exp(-since * 2.2) * smoothstep(0.0, 0.05, since);
    ripple *= smoothstep(0.1, 0.25, rho) * (0.5 + uBass) * alive;
    planeCol += palette(0.85) * ripple * 0.6;
    planeA += ripple * 0.45;

    for (int k = 0; k < ORB_N; k++) {
        vec4 st = orbState(k);
        float r = orbRadius(k);
        float dpx = abs(rho - r) / fw;           // distance to the orbit, pixels
        if (dpx > 12.0) {
            continue;                            // far from this orbit and its trail
        }
        // Faint orbit circle (brightens as the beat ripple passes).
        float boost = 1.0 + 3.0 * exp(-pow((r - R) / 0.05, 2.0)) * exp(-since * 2.5);
        float line = clamp(0.9 - dpx, 0.0, 1.0) * 0.33 * p_lines * boost * alive;
        // Trail: an arc behind the planet, fading and thinning with age.
        float level = st.b;
        float omega = 0.11 * pow(r, -1.5) * (0.35 + 1.4 * level);
        float L = clamp((0.5 + 1.8 * omega) * p_trails, 0.0, 5.5);
        float behind = mod(st.r - phi, TAU);     // radians behind the planet
        float age = L > 1e-3 ? behind / L : 2.0;
        float trail = 0.0;
        if (age < 1.0) {
            float f = 1.0 - age;
            float w = mix(0.5, 0.9 + 2.5 * orbSize(k, level) / px * 0.25, f * f);
            trail = clamp(w - dpx + 0.5, 0.0, 1.0) * f * f * (0.55 + 0.45 * level) * alive;
        }
        vec3 c = palette(orbHue(k));
        planeCol += c * (line + trail * 1.1);
        planeA += line * 0.8 + trail * 0.9;
    }
    planeA = clamp(planeA, 0.0, 1.0);
    vec4 acc = vec4(planeCol, planeA);
    if (uTransparent < 0.5) {
        // Window / full screen: a quiet backdrop with a few far stars.
        float cs = 9.0 * uResolution.y / 540.0;
        vec2 cell = floor(gl_FragCoord.xy / cs);
        vec2 sp = (cell + 0.3 + 0.4 * hash22(cell + 5.7)) * cs;
        float sr = 0.7 * uResolution.y / 540.0 + 0.3;
        float star = step(0.93, hash12(cell)) * (0.08 + 0.3 * hash12(cell + 3.1))
                   * exp(-dot(gl_FragCoord.xy - sp, gl_FragCoord.xy - sp) / (sr * sr));
        vec3 bg = palette(0.03) * 0.8 + vec3(star) * palette(0.8);
        acc = over(acc, vec4(bg, 1.0));
    }

    // ---- Sun ----
    vec3 sunV = orbView(vec3(0.0));
    vec2 sunS = orbScreen(sunV);
    float pulse = easeOutCubic(uBeat) * 0.15;
    float sunR = 0.055 * (1.0 + 0.22 * uBass + pulse) * mix(1.0, 0.85, uSilence);
    float sd = length(s - sunS);
    float sunCover = clamp((sunR - sd) / px + 0.5, 0.0, 1.0);
    float limb = sqrt(max(1.0 - (sd * sd) / (sunR * sunR), 0.0));
    vec3 sunCol = mix(palette(0.75), vec3(1.0, 0.98, 0.92), 0.35 + 0.4 * limb) * (0.9 + 0.6 * limb);
    float corona = glowFalloff(max(sd - sunR, 0.0), sunR * (0.5 + 0.6 * uBass + pulse * 2.0));
    corona *= smoothstep(sunR * 9.0, sunR, sd) * (0.35 + 0.6 * uBass + 0.5 * pulse) * alive;
    vec4 sunLayer = vec4(sunCol * sunCover, sunCover);
    vec4 coronaLayer = vec4(palette(0.8) * corona, corona * 0.8);

    // Plane points behind the sun are hidden by its disc.
    float behindSun = step(0.0, g.y) * sunCover;
    acc.rgb *= 1.0 - behindSun;
    acc.a *= 1.0 - behindSun;

    // ---- Planets: far ones under the sun, near ones over it ----
    vec4 farP = vec4(0.0);
    vec4 nearP = vec4(0.0);
    for (int k = 0; k < ORB_N; k++) {
        vec4 st = orbState(k);
        float r = orbRadius(k);
        vec3 p3 = vec3(cos(st.r), sin(st.r), 0.0) * r;
        vec3 v = orbView(p3);
        vec2 ps = orbScreen(v);
        float rad = orbSize(k, st.b) * ORB_CAM / v.z;
        vec4 pl = planet(k, s, v, ps, rad, sunV, st.b);
        pl *= alive * 0.5 + 0.5;
        if (v.z > sunV.z) {
            farP = over(farP, pl);
        } else {
            nearP = over(nearP, pl);
        }
    }
    // Rings round the giant (planet 5), in the orbital plane: the far half
    // goes under the planets, the near half over everything.
    vec4 st5 = orbState(5);
    vec2 c5 = vec2(cos(st5.r), sin(st5.r)) * orbRadius(5);
    float rp = orbSize(5, st5.b) / orbZoom();          // planet radius in plane units
    float rr = length(g - c5) / rp;
    float ringFw = max(fwidth(rr), 1e-4);
    float band1 = clamp((rr - 1.55) / ringFw + 0.5, 0.0, 1.0) * clamp((2.45 - rr) / ringFw + 0.5, 0.0, 1.0);
    float gap = 1.0 - 0.7 * clamp(1.0 - abs(rr - 2.0) / max(ringFw * 1.5, 0.04), 0.0, 1.0);
    float ringA = band1 * gap * (0.55 + 0.3 * sin(rr * 9.0)) * alive;
    vec4 ring = vec4(palette(0.78) * ringA * (0.75 + 0.5 * st5.b), ringA * 0.9);
    bool ringFar = g.y > c5.y;
    if (ringFar) {
        acc = over(ring, acc);
    }
    acc = over(farP, acc);
    acc = over(coronaLayer, acc);
    acc = over(sunLayer, acc);
    acc = over(nearP, acc);
    if (!ringFar) {
        acc = over(ring, acc);
    }
    fragColor = acc;
}
