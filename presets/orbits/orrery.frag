// Orbits: the whole orrery in one pass, composited back to front:
// orbital plane (orbit circles, trails, the kick's gravity wave, note
// bells), planets behind the sun, the sun, planets in front, hi-hat
// glints. Output is premultiplied; with a transparent surface the
// background stays at alpha 0.
#include "orbits.glsl"

// Premultiplied "over".
vec4 over(vec4 top, vec4 under) {
    return top + under * (1.0 - top.a);
}

// Shaded planet k as a premultiplied colour at screen point s. `chime` is
// its note bell (0..1): the atmosphere and halo flare in the planet's own
// colour.
vec4 planet(int k, vec2 s, vec3 v, vec2 ps, float rad, vec3 sunV, float level, float chime) {
    vec2 d = s - ps;
    float dist = length(d);
    float px = 2.0 / uResolution.y;
    if (dist > rad * 4.0 + 4.0 * px) {
        return vec4(0.0);   // beyond halo and rim: most pixels stop here
    }
    vec3 albedo = palette(orbHue(k));
    float cover = clamp((rad - dist) / px + 0.5, 0.0, 1.0);
    // Faint dark rim just outside the disc keeps it readable on bright desktops.
    float rim = smoothstep(rad + 2.0 * px, rad, dist) * 0.15;
    // Soft halo that swells with the planet's band and its note.
    float halo = glowFalloff(max(dist - rad, 0.0), rad * (0.6 + 0.9 * chime)) * smoothstep(rad * 4.0, rad, dist)
               * (0.08 + 0.45 * level + 0.7 * chime);
    if (cover <= 0.0) {
        vec3 hc = mix(palette(0.8), albedo, 0.5 * chime) * halo;
        return vec4(hc, max(halo * 0.7, rim * uTransparent));
    }
    vec2 q = d / rad;
    float zz = sqrt(max(1.0 - dot(q, q), 0.0));
    vec3 n = vec3(q, -zz);                     // view space, z away from camera
    vec3 L = normalize(sunV - v);
    float lit = dot(n, L);
    float day = smoothstep(-0.15, 0.25, lit);
    // Soft banding on the giants.
    if (k >= 5) {
        albedo *= 0.85 + 0.15 * sin(q.y * 14.0 + float(k));
    }
    // Sunlight plus a soft fill from the viewer, so night sides read as
    // dusky globes rather than holes; a ringing planet glows from within.
    float fill = 0.3 + 0.18 * zz + 0.35 * chime;
    vec3 col = albedo * (fill + 1.0 * day * max(lit, 0.0) + 0.2 * day);
    // Emissive atmosphere rim all round (brighter on the lit side, with
    // the band and with its note): the outline glows even on the night side.
    float fres = pow(1.0 - zz, 2.5);
    col += mix(albedo, palette(0.9), 0.5) * fres * (0.35 + 0.5 * day) * (0.6 + 0.8 * level + 1.6 * chime);
    // On the desktop the planet's alpha follows its light: the night side
    // lets the wallpaper through instead of making a black dot.
    float light = max(col.r, max(col.g, col.b));
    float a = cover * mix(1.0, clamp(light * light * 2.2, 0.0, 1.0), uTransparent);
    return vec4(min(col, vec3(1.0)) * a, a);
}

// A hi-hat glint: a small four-pointed star on a planet, `env` 0..1.
float glint(vec2 d, float rad, float env, float px) {
    if (env < 0.01) {
        return 0.0;
    }
    float arm = rad * 2.0 + 0.09 * env;
    float w = 1.4 * px;
    float star = exp(-abs(d.x) / (arm * 0.3)) * exp(-(d.y * d.y) / (w * w))
               + exp(-abs(d.y) / (arm * 0.3)) * exp(-(d.x * d.x) / (w * w));
    float core = exp(-dot(d, d) / (rad * rad * 2.5));
    return env * clamp(star + 0.8 * core, 0.0, 1.5);
}

void main() {
    vec2 s = centered();
    float px = 2.0 / uResolution.y;
    float alive = 1.0 - 0.5 * uSilence;

    // ---- Shared state ----
    vec4 kick = orbTrack(T_KICK);
    vec4 snare = orbTrack(T_SNARE);
    vec4 rs = orbTrack(T_RISER);
    float build = orbWind(rs);
    float open = orbOpen(rs);
    float kickEnv = orbEnv(kick, 0.18);
    // The snare's whip: the trails shoot out (length eases back over
    // ~0.2 s) and crack white-hot at the hit itself (~0.15 s).
    float whip = orbEnv(snare, 0.22);
    float crack = orbEnv(snare, 0.15);
    // The kick's gravity wave runs out across the plane in about half a
    // second; the drop's first kick sends the biggest one.
    float shockR = 0.06 + 2.1 * kick.r;
    float shockA = kick.b * exp(-kick.r * 3.2) * (1.0 + 0.8 * rs.b * exp(-rs.g / 0.8)) * alive;
    // Riser: the orbits draw in towards the sun as it builds; after the
    // drop they stay a little wider.
    float scale = 1.0 - 0.17 * build + 0.07 * open;

    vec4 st[ORB_N];
    vec4 bell[ORB_N];
    float orbit[ORB_N];
    for (int k = 0; k < ORB_N; k++) {
        st[k] = orbState(k);
        bell[k] = orbBell(k);
        float r0 = orbRadius(k);
        // The wave pushes each orbit outwards as it passes.
        float push = (0.035 + 0.035 * r0) * shockA * exp(-pow((r0 - shockR) / 0.11, 2.0));
        orbit[k] = r0 * scale + push;
    }

    // ---- Orbital plane ----
    vec2 g = orbPlane(s);
    float rho = length(g);
    float phi = atan(g.y, g.x);
    float fw = max(fwidth(rho), 1e-5);          // plane units per pixel (radially)
    vec3 planeCol = vec3(0.0);
    float planeA = 0.0;

    // The gravity wave: a crisp ring with a faint wake inside it.
    float wd = rho - shockR * scale;
    float shock = exp(-pow(wd / max(0.016 + 0.03 * kick.r, 1.5 * fw), 2.0))
               + 0.25 * exp(-pow(wd / 0.12, 2.0)) * step(wd, 0.0);
    shock *= shockA * smoothstep(0.08, 0.2, rho);
    planeCol += palette(0.85) * shock * 0.8;
    planeA += shock * 0.55;
    // Note bells go on top of the trails, so a note still reads over a
    // riser's long bright trails.
    vec3 bellCol = vec3(0.0);
    float bellA = 0.0;

    for (int k = 0; k < ORB_N; k++) {
        float r = orbit[k];
        vec3 c = palette(orbHue(k));
        // After a drop the trails burn a shade hotter.
        vec3 ct = palette(min(orbHue(k) + 0.12 * open, 1.0));
        // Note bell: a ring that springs from the planet across the plane
        // and is gone in about a third of a second, so in a fast run each
        // note reads on its own.
        float nt = bell[k].r;
        if (nt < 0.4) {
            vec2 pk = vec2(cos(st[k].r), sin(st[k].r)) * r;
            float dn = length(g - pk);
            float rn = 0.03 + 0.17 * (1.0 - exp(-nt * 10.0));
            float wn = max(0.008 + 0.03 * nt + 0.006 * build, 1.3 * fw);
            float chimeRing = bell[k].g * exp(-nt * 9.0) * exp(-pow((dn - rn) / wn, 2.0)) * alive;
            chimeRing = clamp(chimeRing * (1.0 + 0.6 * build), 0.0, 1.0);
            bellCol += mix(c, vec3(1.0), 0.5) * chimeRing;
            bellA += chimeRing * 0.9;
        }

        float dpx = abs(rho - r) / fw;           // distance to the orbit, pixels
        if (dpx > 12.0) {
            continue;                            // far from this orbit and its trail
        }
        // Faint orbit circle: it brightens as the gravity wave passes and
        // as a riser builds.
        float r0 = orbRadius(k);
        float boost = 1.0 + 4.0 * exp(-pow((r0 - shockR) / 0.06, 2.0)) * shockA + 2.5 * build + 1.0 * open;
        float line = clamp(0.9 - dpx, 0.0, 1.0) * 0.33 * p_lines * boost * alive;
        // Trail: an arc behind the planet, fading and thinning with age.
        // It grows with the planet's speed, whips out on the snare and
        // stretches as a riser builds.
        float level = st[k].b;
        float omega = st[k].a;
        float L = (0.5 + 1.8 * omega + whip * (1.8 + 2.4 * (1.0 - r0))) * (1.0 + 0.8 * build + 0.5 * open);
        L = clamp(L * p_trails, 0.0, 5.8);
        float behind = mod(st[k].r - phi, TAU);  // radians behind the planet
        float age = L > 1e-3 ? behind / L : 2.0;
        float trail = 0.0;
        if (age < 1.0) {
            float f = 1.0 - age;
            float w = mix(0.5, 0.9 + 2.5 * orbSize(k, level) / px * 0.25, f * f) + crack * 0.006 / px;
            // On the snare the whole whipped-out trail burns, not just its head.
            trail = clamp(w - dpx + 0.5, 0.0, 1.0) * mix(f * f, f, 0.7 * crack) * (0.55 + 0.45 * level) * alive;
            trail *= 1.0 + 0.5 * whip + 0.8 * crack;
        }
        vec3 tc = mix(ct, vec3(1.0, 0.97, 0.9), 0.55 * crack);
        planeCol += c * line + tc * trail * 1.1;
        planeA += line * 0.8 + trail * 0.9;
    }
    planeA = clamp(planeA, 0.0, 1.0);
    vec4 acc = over(vec4(bellCol, clamp(bellA, 0.0, 1.0)), vec4(planeCol, planeA));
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
    // It breathes with the bass, punches on each kick and swells as a riser
    // gathers.
    vec3 sunV = orbView(vec3(0.0));
    vec2 sunS = orbScreen(sunV);
    float pulse = kickEnv * 0.4;
    float sunR = 0.055 * (1.0 + 0.18 * uBass + pulse + 0.25 * build + 0.12 * open) * mix(1.0, 0.85, uSilence);
    float sd = length(s - sunS);
    float sunCover = clamp((sunR - sd) / px + 0.5, 0.0, 1.0);
    float limb = sqrt(max(1.0 - (sd * sd) / (sunR * sunR), 0.0));
    vec3 sunCol = mix(palette(0.75), vec3(1.0, 0.98, 0.92), 0.35 + 0.4 * limb) * (0.9 + 0.6 * limb);
    float corona = glowFalloff(max(sd - sunR, 0.0), sunR * (0.5 + 0.5 * uBass + pulse * 2.0));
    corona *= smoothstep(sunR * 9.0, sunR, sd) * (0.3 + 0.5 * uBass + 0.7 * pulse + 0.3 * build) * alive;
    vec4 sunLayer = vec4(sunCol * sunCover, sunCover);
    vec4 coronaLayer = vec4(palette(0.8) * corona, corona * 0.8);

    // Plane points behind the sun are hidden by its disc.
    float behindSun = step(0.0, g.y) * sunCover;
    acc.rgb *= 1.0 - behindSun;
    acc.a *= 1.0 - behindSun;

    // ---- Planets: far ones under the sun, near ones over it ----
    vec4 farP = vec4(0.0);
    vec4 nearP = vec4(0.0);
    float spark = 0.0;
    for (int k = 0; k < ORB_N; k++) {
        float r = orbit[k];
        vec3 p3 = vec3(cos(st[k].r), sin(st[k].r), 0.0) * r;
        vec3 v = orbView(p3);
        vec2 ps = orbScreen(v);
        // A ringing planet flares; brighter under a riser, so a note still
        // stands out against the long bright trails.
        float chime = bell[k].g * exp(-bell[k].r / 0.22) * (1.0 + 0.8 * build);
        float rad = orbSize(k, st[k].b) * (1.0 + 0.3 * chime) * ORB_CAM / v.z;
        vec4 pl = planet(k, s, v, ps, rad, sunV, st[k].b, chime);
        pl *= alive * 0.5 + 0.5;
        if (v.z > sunV.z) {
            farP = over(farP, pl);
        } else {
            nearP = over(nearP, pl);
        }
        if (k < HAT_PLANETS) {
            spark += glint(s - ps, rad, bell[k].a * exp(-bell[k].b / 0.09), px);
        }
    }
    // Rings round the giant (planet 5), in the orbital plane: the far half
    // goes under the planets, the near half over everything.
    vec2 c5 = vec2(cos(st[5].r), sin(st[5].r)) * orbit[5];
    float rp = orbSize(5, st[5].b) / orbZoom();          // planet radius in plane units
    float rr = length(g - c5) / rp;
    float ringFw = max(fwidth(rr), 1e-4);
    float band1 = clamp((rr - 1.55) / ringFw + 0.5, 0.0, 1.0) * clamp((2.45 - rr) / ringFw + 0.5, 0.0, 1.0);
    float gap = 1.0 - 0.7 * clamp(1.0 - abs(rr - 2.0) / max(ringFw * 1.5, 0.04), 0.0, 1.0);
    float ringA = band1 * gap * (0.55 + 0.3 * sin(rr * 9.0)) * alive;
    vec4 rings = vec4(palette(0.78) * ringA * (0.75 + 0.5 * st[5].b), ringA * 0.9);
    bool ringFar = g.y > c5.y;
    if (ringFar) {
        acc = over(rings, acc);
    }
    acc = over(farP, acc);
    acc = over(coronaLayer, acc);
    acc = over(sunLayer, acc);
    acc = over(nearP, acc);
    if (!ringFar) {
        acc = over(rings, acc);
    }
    spark = clamp(spark * alive, 0.0, 1.0);
    acc = over(vec4(mix(palette(0.95), vec3(1.0), 0.6) * spark, spark), acc);
    fragColor = acc;
}
