//! Post-processing: bloom, transition mixing and the final composite.
//!
//! Bloom works on the HDR scene at reduced resolution: a soft-threshold
//! bright pass (with firefly suppression) into half resolution, a chain of
//! 5-tap downsamples, then 3x3 tent upsamples accumulated additively back up
//! the chain. The composite adds the result to the scene, applies colour
//! grading and a gentle highlight roll-off, and writes **premultiplied**
//! output. For transparent surfaces alpha is raised wherever bloom adds
//! light, so glow stays visible over any wallpaper and the output is always
//! a valid premultiplied colour (rgb <= alpha).
//!
//! The optional **backdrop** (transparent surfaces only) blurs the scene's
//! coverage at a small fixed resolution and composites a dark, soft halo
//! *under* the content, so additive glow stays readable on light wallpapers.
//!
//! An optional **background image** (premultiplied, mipmapped) goes under
//! everything: the composite is "visuals over halo over image", fitted to
//! the output (cover, contain, stretch or center). It keeps its own opacity,
//! so the visuals can fade out over silence while the image stays.

use glow::HasContext;

use crate::gl_util::{bind_texture_unit, engine_program, uniform, RenderTarget, Sampling};
use crate::image::RgbaImage;
use crate::runtime::{apply_blend, SCENE_FORMAT};
use crate::settings::PostValues;
use crate::shader::FULLSCREEN_VERTEX;
use crate::RenderError;
use sonolux_core::config::BackgroundFit;
use sonolux_core::preset::Blend;

/// Bloom pyramid depth. Level 0 is half the scene resolution, at most
/// [`BLOOM_BASE_HEIGHT`] tall (see [`bloom_plan`]).
const BLOOM_LEVELS: usize = 5;
/// Tallest first bloom level: half of a 1080-line scene. Taller scenes start
/// the pyramid smaller, so the glow covers the same share of the picture as
/// at 1080p and costs the same, instead of growing with the pixel count.
const BLOOM_BASE_HEIGHT: u32 = 540;
/// [`BLOOM_BASE_HEIGHT`] when drawing on the CPU: a quarter of 1080 lines.
/// Every bloom texel costs float texture reads, which software rendering
/// pays for on the CPU; the glow only loses a little of its tightest halo.
const BLOOM_BASE_HEIGHT_SOFTWARE: u32 = 270;
/// Brightness where bloom starts (soft knee below it).
const BLOOM_THRESHOLD: f32 = 0.55;
const BLOOM_KNEE: f32 = 0.35;

const PREFILTER_FS: &str = "#version 330 core
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uSrc;
uniform vec2 uTexel;
uniform vec4 uThreshold; // threshold, threshold - knee, 2 * knee, 0.25 / knee

vec3 brightPass(vec3 c) {
    float br = max(c.r, max(c.g, c.b));
    float soft = clamp(br - uThreshold.y, 0.0, uThreshold.z);
    soft = soft * soft * uThreshold.w;
    return c * (max(soft, br - uThreshold.x) / max(br, 1e-4));
}

// Weight by inverse brightness so single very bright pixels do not flicker.
vec4 tap(vec2 uv) {
    vec3 c = max(texture(uSrc, uv).rgb, 0.0);
    float w = 1.0 / (1.0 + max(c.r, max(c.g, c.b)));
    return vec4(c * w, w);
}

void main() {
    vec4 s = tap(vUv + uTexel * vec2(-1.0, -1.0)) + tap(vUv + uTexel * vec2(1.0, -1.0))
           + tap(vUv + uTexel * vec2(-1.0, 1.0)) + tap(vUv + uTexel * vec2(1.0, 1.0));
    fragColor = vec4(brightPass(s.rgb / max(s.a, 1e-4)), 1.0);
}
";

const DOWN_FS: &str = "#version 330 core
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uSrc;
uniform vec2 uTexel;
void main() {
    vec3 s = texture(uSrc, vUv).rgb * 4.0;
    s += texture(uSrc, vUv + uTexel * vec2(-1.0, -1.0)).rgb;
    s += texture(uSrc, vUv + uTexel * vec2(1.0, -1.0)).rgb;
    s += texture(uSrc, vUv + uTexel * vec2(-1.0, 1.0)).rgb;
    s += texture(uSrc, vUv + uTexel * vec2(1.0, 1.0)).rgb;
    fragColor = vec4(s * 0.125, 1.0);
}
";

const UP_FS: &str = "#version 330 core
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uSrc;
uniform vec2 uTexel;
void main() {
    vec2 d = uTexel;
    vec3 s = texture(uSrc, vUv).rgb * 4.0;
    s += (texture(uSrc, vUv + vec2(-d.x, 0.0)).rgb + texture(uSrc, vUv + vec2(d.x, 0.0)).rgb
        + texture(uSrc, vUv + vec2(0.0, -d.y)).rgb + texture(uSrc, vUv + vec2(0.0, d.y)).rgb) * 2.0;
    s += texture(uSrc, vUv - d).rgb + texture(uSrc, vUv + d).rgb
        + texture(uSrc, vUv + vec2(d.x, -d.y)).rgb + texture(uSrc, vUv + vec2(-d.x, d.y)).rgb;
    fragColor = vec4(s / 16.0, 1.0);
}
";

/// Height of the backdrop's low-resolution coverage buffer (never more than
/// half the output). A fixed size keeps the halo's look and cost independent
/// of the output resolution.
const HALO_HEIGHT: u32 = 160;

/// Scene coverage (how much of the pixel the content occupies) into the
/// small halo buffer. `uStep` is the source-texel step between the 4x4 taps
/// that average the block of source pixels behind each halo pixel.
const COVER_FS: &str = "#version 330 core
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uSrc;
uniform vec2 uStep;
void main() {
    float sum = 0.0;
    for (int y = 0; y < 4; y++) {
        for (int x = 0; x < 4; x++) {
            vec4 s = texture(uSrc, vUv + uStep * (vec2(float(x), float(y)) - 1.5));
            sum += clamp(max(s.a, max(s.r, max(s.g, s.b))), 0.0, 1.0);
        }
    }
    fragColor = vec4(vec3(sum * (1.0 / 16.0)), 1.0);
}
";

/// Separable 9-tap Gaussian (sigma 2 texels).
const HALO_BLUR_FS: &str = "#version 330 core
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uSrc;
uniform vec2 uStep; // one texel along the blur direction
void main() {
    const float w[5] = float[5](0.2042, 0.1802, 0.1238, 0.0663, 0.0276);
    float s = texture(uSrc, vUv).r * w[0];
    for (int i = 1; i < 5; i++) {
        s += (texture(uSrc, vUv + uStep * float(i)).r + texture(uSrc, vUv - uStep * float(i)).r) * w[i];
    }
    fragColor = vec4(vec3(s), 1.0);
}
";

const MIX_FS: &str = "#version 330 core
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uFrom;
uniform sampler2D uTo;
uniform float uProgress;
uniform int uMode;      // 0 = crossfade, 1 = dissolve
uniform float uSeed;
uniform vec2 uSize;

float hash(vec2 p) {
    uvec2 q = uvec2(ivec2(p)) * uvec2(1597334673u, 3812015801u);
    uint n = (q.x ^ q.y) * 1597334673u;
    return float(n >> 8u) * (1.0 / 16777216.0);
}

float vnoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = hash(i);
    float b = hash(i + vec2(1.0, 0.0));
    float c = hash(i + vec2(0.0, 1.0));
    float d = hash(i + vec2(1.0, 1.0));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

void main() {
    vec4 a = texture(uFrom, vUv);
    vec4 b = texture(uTo, vUv);
    float p = clamp(uProgress, 0.0, 1.0);
    if (uMode == 0) {
        fragColor = mix(a, b, p * p * (3.0 - 2.0 * p));
        return;
    }
    // Dissolve: an organic noise field decides when each pixel switches;
    // a soft, slightly glowing front sweeps through it.
    vec2 q = vUv * vec2(uSize.x / uSize.y, 1.0) * 3.0 + uSeed * 37.0;
    float n = 0.55 * vnoise(q) + 0.3 * vnoise(q * 2.7 + 11.0) + 0.15 * vnoise(q * 7.1 + 23.0);
    const float w = 0.12;
    float e = smoothstep(n - w, n + w, p * (1.0 + 2.0 * w) - w);
    vec4 c = mix(a, b, e);
    // The front glows with the light of whatever it passes over, so empty
    // (transparent) areas stay empty.
    float rim = (1.0 - abs(2.0 * e - 1.0)) * (1.0 - abs(2.0 * p - 1.0));
    c.rgb += max(a.rgb, b.rgb) * rim * 0.9;
    c.a = max(c.a, min(1.0, max(c.r, max(c.g, c.b))));
    fragColor = c;
}
";

const COMPOSITE_FS: &str = "#version 330 core
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uScene;
uniform sampler2D uBloomTex;
uniform sampler2D uHalo;
uniform float uBackdrop;
uniform float uBloom;
uniform float uOpacity;
uniform float uTransparent;
uniform float uSaturation;
uniform float uVignette;
uniform float uGrain;
uniform float uChroma;
uniform float uFrameNo;
uniform vec2 uOutSize;
uniform sampler2D uBg;
uniform float uBgOpacity; // 0 = no background image
uniform vec4 uBgXform;    // output uv -> image uv: (uv - 0.5) * xy + 0.5
uniform float uBgBars;    // 1: outside the image is black (contain, center)
uniform float uFetch;     // 1: the scene matches the output pixel for pixel

float max3(vec3 c) { return max(c.r, max(c.g, c.b)); }

// Identity below the knee, smooth shoulder towards 1 above it, and very
// bright light drifts towards white like an overexposed sensor.
vec3 rolloff(vec3 c) {
    const float knee = 0.8;
    float m = max3(c);
    if (m <= knee) return c;
    const float range = 1.0 - knee;
    float mm = knee + range * (1.0 - exp(-(m - knee) / range));
    vec3 scaled = c * (mm / m);
    float white = clamp((m - 1.0) / (m + 1.0), 0.0, 1.0) * 0.6;
    return mix(scaled, vec3(mm), white);
}

float hash(vec2 p, float s) {
    uvec3 v = uvec3(uvec2(ivec2(p)), uint(s));
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v ^= v >> 16u;
    v.x += v.y * v.z;
    return float(v.x >> 8u) * (1.0 / 16777216.0);
}

void main() {
    vec2 uv = vUv;
    vec4 s;
    if (uChroma > 0.0) {
        vec2 d = (uv - 0.5) * uChroma * 0.01;
        vec4 r = texture(uScene, uv + d);
        vec4 g = texture(uScene, uv);
        vec4 b = texture(uScene, uv - d);
        s = vec4(r.r, g.g, b.b, max(g.a, max(r.a, b.a)));
    } else if (uFetch > 0.5) {
        // No filtering needed: far cheaper when drawing on the CPU.
        s = texelFetch(uScene, ivec2(gl_FragCoord.xy), 0);
    } else {
        s = texture(uScene, uv);
    }
    vec3 light = max(s.rgb, 0.0);
    if (uBloom > 0.0) {
        // Cut the faintest tail so glow ends cleanly: transparent surfaces
        // return to exactly zero alpha away from the visuals.
        vec3 b = texture(uBloomTex, uv).rgb * uBloom;
        light += max(b - 0.004, 0.0) * 1.004;
    }
    float l = dot(light, vec3(0.2126, 0.7152, 0.0722));
    light = max(mix(vec3(l), light, uSaturation), 0.0);
    if (uTransparent < 0.5 && uVignette > 0.0) {
        vec2 p = (uv - 0.5) * vec2(uOutSize.x / uOutSize.y, 1.0);
        light *= 1.0 - uVignette * smoothstep(0.25, 1.05, length(p));
    }
    light = rolloff(light);
    // Coverage: transparent surfaces, and anything over a background image,
    // need to know how much the visuals hide what is under them.
    bool layered = uTransparent > 0.5 || uBgOpacity > 0.0;
    float a = layered ? clamp(max(s.a, max3(light)), 0.0, 1.0) : 1.0;
    // Backdrop: a soft black shadow under the content. Premultiplied over:
    // black adds no colour, only alpha, so rgb <= alpha still holds.
    float total = a;
    if (layered && uBackdrop > 0.0) {
        float cover = texture(uHalo, uv).r;
        float shade = (1.0 - exp(-cover * (3.0 + 9.0 * uBackdrop))) * (0.25 + 0.65 * uBackdrop);
        total = a + (1.0 - a) * shade;
    }

    float n1 = hash(gl_FragCoord.xy, uFrameNo);
    float n2 = hash(gl_FragCoord.xy + 4099.0, uFrameNo);
    if (uGrain > 0.0) {
        // Luminance grain, strongest in the mid-tones, never on empty pixels.
        float mid = 4.0 * l * (1.0 - min(l, 1.0));
        light *= 1.0 + (n1 - 0.5) * uGrain * 0.35 * (0.35 + mid);
    }
    // Triangular dither hides 8-bit banding in soft glows.
    light += (n1 + n2 - 1.0) / 255.0 * step(1.0 / 255.0, a);
    light = clamp(light, 0.0, a);
    vec4 c = vec4(light, total) * uOpacity;
    if (uBgOpacity > 0.0) {
        vec2 buv = (uv - 0.5) * uBgXform.xy + 0.5;
        bool inside = all(greaterThanEqual(buv, vec2(0.0))) && all(lessThanEqual(buv, vec2(1.0)));
        // Rows are stored top first: flip to GL's bottom-up texture space.
        vec4 bg = inside || uBgBars < 0.5 ? texture(uBg, vec2(buv.x, 1.0 - buv.y)) : vec4(0.0, 0.0, 0.0, 1.0);
        c += bg * uBgOpacity * (1.0 - c.a);
    }
    fragColor = c;
}
";

/// Values for one composite.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CompositeParams {
    pub post: PostValues,
    pub opacity: f32,
    pub transparent: bool,
    /// Dark halo strength 0..1 (transparent surfaces only).
    pub backdrop: f32,
    /// Opacity of the background image, if there is one.
    pub background_opacity: f32,
}

/// A background image uploaded to the GPU.
#[derive(Debug)]
struct Background {
    tex: glow::Texture,
    size: (u32, u32),
    fit: BackgroundFit,
}

/// The bloom pyramid for a `scene` of that many pixels: the size of its
/// first level and how many levels to sum.
///
/// With `software` the first level is smaller (see
/// [`BLOOM_BASE_HEIGHT_SOFTWARE`]) and the pyramid one level shorter when
/// that halves it, so the glow reaches as far across the picture as on the
/// GPU and keeps its brightness (the composite divides by the level count).
pub(crate) fn bloom_plan(scene: (u32, u32), software: bool) -> ((u32, u32), usize) {
    let full = bloom_base(scene, BLOOM_BASE_HEIGHT);
    if !software {
        return (full, BLOOM_LEVELS);
    }
    let base = bloom_base(scene, BLOOM_BASE_HEIGHT_SOFTWARE);
    // Halvings between the two first levels, to the nearest whole one.
    let ratio = f64::from(full.1) / f64::from(base.1.max(1));
    let fewer = ratio.max(1.0).log2().round() as usize;
    (base, BLOOM_LEVELS.saturating_sub(fewer).max(2))
}

/// Size of the first bloom level for a `scene` of that many pixels.
///
/// Half the scene, but no taller than `cap` (same aspect ratio), and never
/// less than a quarter of the scene: the prefilter's four bilinear taps, one
/// source texel either side, cover a 4x4-texel footprint, so up to a quarter
/// it skips no pixel (thin bright lines do not shimmer).
fn bloom_base(scene: (u32, u32), cap: u32) -> (u32, u32) {
    let (sw, sh) = (scene.0.max(1), scene.1.max(1));
    let half = ((sw / 2).max(1), (sh / 2).max(1));
    if half.1 <= cap {
        return half;
    }
    let h = cap.max(sh.div_ceil(4)).min(half.1);
    let w = (u64::from(sw) * u64::from(h) + u64::from(sh) / 2) / u64::from(sh);
    let w = u32::try_from(w).unwrap_or(half.0).clamp(1, half.0);
    (w, h)
}

/// Output uv to image uv scale for `fit`, and whether the area outside the
/// image shows black bars.
pub(crate) fn fit_transform(fit: BackgroundFit, out: (u32, u32), image: (u32, u32)) -> ([f32; 2], bool) {
    let (ow, oh) = (out.0.max(1) as f32, out.1.max(1) as f32);
    let (iw, ih) = (image.0.max(1) as f32, image.1.max(1) as f32);
    let scale = match fit {
        BackgroundFit::Stretch => return ([1.0, 1.0], false),
        BackgroundFit::Cover => (ow / iw).max(oh / ih),
        BackgroundFit::Contain => (ow / iw).min(oh / ih),
        BackgroundFit::Center => 1.0,
    };
    ([ow / (iw * scale), oh / (ih * scale)], fit != BackgroundFit::Cover)
}

#[derive(Debug)]
struct Program {
    program: glow::Program,
    locs: Vec<Option<glow::UniformLocation>>,
}

impl Program {
    fn new(gl: &glow::Context, name: &str, fragment: &str, uniforms: &[&str]) -> Result<Self, RenderError> {
        let program = engine_program(gl, name, FULLSCREEN_VERTEX, fragment)?;
        let locs = uniforms.iter().map(|u| uniform(gl, program, u)).collect();
        Ok(Self { program, locs })
    }

    fn loc(&self, i: usize) -> Option<&glow::UniformLocation> {
        self.locs.get(i).and_then(Option::as_ref)
    }
}

/// Transition mixing style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MixMode {
    Crossfade = 0,
    Dissolve = 1,
}

#[derive(Debug)]
pub(crate) struct Post {
    prefilter: Program,
    down: Program,
    up: Program,
    mix: Program,
    composite: Program,
    halo_cover: Program,
    halo_blur: Program,
    levels: Vec<RenderTarget>,
    levels_for: (u32, u32),
    /// Levels the pyramid was planned with (the composite divides by it).
    levels_planned: usize,
    /// Drawing on the CPU: a cheaper bloom pyramid (see [`bloom_plan`]).
    software: bool,
    /// Backdrop ping-pong buffers (the blurred coverage ends in the first).
    halo: Vec<RenderTarget>,
    halo_for: (u32, u32),
    mix_target: Option<RenderTarget>,
    background: Option<Background>,
    frame: u32,
}

// Uniform indices of the bloom programs (order of the name lists in `Post::new`).
const TEXEL: usize = 1;
const THRESHOLD: usize = 2;

/// A texture to read plus its size (copyable, so it can refer to targets
/// owned by `Post` itself).
#[derive(Debug, Clone, Copy)]
pub(crate) struct SceneRef {
    pub tex: glow::Texture,
    pub size: (u32, u32),
}

impl SceneRef {
    pub fn of(t: &RenderTarget) -> Self {
        Self { tex: t.tex, size: (t.width, t.height) }
    }
}

impl Post {
    pub fn new(gl: &glow::Context) -> Result<Self, RenderError> {
        let sampler = |p: &Program, name: &str, unit: i32| {
            // SAFETY: crate-wide GL contract (see gl_util).
            unsafe {
                gl.use_program(Some(p.program));
                gl.uniform_1_i32(uniform(gl, p.program, name).as_ref(), unit);
                gl.use_program(None);
            }
        };
        let prefilter = Program::new(gl, "bloom-prefilter", PREFILTER_FS, &["uSrc", "uTexel", "uThreshold"])?;
        let down = Program::new(gl, "bloom-down", DOWN_FS, &["uSrc", "uTexel"])?;
        let up = Program::new(gl, "bloom-up", UP_FS, &["uSrc", "uTexel"])?;
        let mix = Program::new(gl, "transition-mix", MIX_FS, &["uProgress", "uMode", "uSeed", "uSize"])?;
        let composite = Program::new(
            gl,
            "composite",
            COMPOSITE_FS,
            &[
                "uBloom",
                "uOpacity",
                "uTransparent",
                "uSaturation",
                "uVignette",
                "uGrain",
                "uChroma",
                "uFrameNo",
                "uOutSize",
                "uBackdrop",
                "uBgOpacity",
                "uBgXform",
                "uBgBars",
                "uFetch",
            ],
        )?;
        let halo_cover = Program::new(gl, "backdrop-cover", COVER_FS, &["uSrc", "uStep"])?;
        let halo_blur = Program::new(gl, "backdrop-blur", HALO_BLUR_FS, &["uSrc", "uStep"])?;
        sampler(&halo_cover, "uSrc", 0);
        sampler(&halo_blur, "uSrc", 0);
        for p in [&prefilter, &down, &up] {
            sampler(p, "uSrc", 0);
        }
        sampler(&mix, "uFrom", 0);
        sampler(&mix, "uTo", 1);
        sampler(&composite, "uScene", 0);
        sampler(&composite, "uBloomTex", 1);
        sampler(&composite, "uHalo", 2);
        sampler(&composite, "uBg", 3);
        Ok(Self {
            prefilter,
            down,
            up,
            mix,
            composite,
            halo_cover,
            halo_blur,
            levels: Vec::new(),
            levels_for: (0, 0),
            levels_planned: BLOOM_LEVELS,
            software: false,
            halo: Vec::new(),
            halo_for: (0, 0),
            mix_target: None,
            background: None,
            frame: 0,
        })
    }

    /// Whether OpenGL draws on the CPU: if so, bloom uses a smaller pyramid
    /// (see [`bloom_plan`]). Takes effect at the next frame.
    pub fn set_software(&mut self, software: bool) {
        if self.software != software {
            self.software = software;
            // Rebuilt at the next composite.
            self.levels_for = (0, 0);
        }
    }

    /// Upload (or with `None`, drop) the background image. `image` holds
    /// premultiplied RGBA, top row first.
    pub fn set_background(
        &mut self,
        gl: &glow::Context,
        image: Option<&RgbaImage>,
        fit: BackgroundFit,
    ) -> Result<(), RenderError> {
        if let Some(old) = self.background.take() {
            // SAFETY: crate-wide GL contract (see gl_util).
            unsafe { gl.delete_texture(old.tex) };
        }
        let Some(image) = image.filter(|i| i.width > 0 && i.height > 0) else { return Ok(()) };
        // SAFETY: crate-wide GL contract (see gl_util); `data` holds
        // width * height * 4 bytes.
        unsafe {
            let tex = gl.create_texture().map_err(RenderError::Gl)?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                image.width as i32,
                image.height as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&image.data)),
            );
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            // Mipmaps: a large photo scaled down to a screen stays smooth.
            gl.generate_mipmap(glow::TEXTURE_2D);
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::LINEAR_MIPMAP_LINEAR as i32,
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.bind_texture(glow::TEXTURE_2D, None);
            self.background = Some(Background { tex, size: (image.width, image.height), fit });
        }
        Ok(())
    }

    /// Change how the background image fills the output.
    pub fn set_background_fit(&mut self, fit: BackgroundFit) {
        if let Some(b) = &mut self.background {
            b.fit = fit;
        }
    }

    /// Blend two scenes into the internal mix target and return it.
    pub fn mix(
        &mut self,
        gl: &glow::Context,
        from: &RenderTarget,
        to: &RenderTarget,
        progress: f32,
        mode: MixMode,
        seed: f32,
    ) -> Result<SceneRef, RenderError> {
        let size = (to.width, to.height);
        if self.mix_target.as_ref().is_none_or(|t| (t.width, t.height) != size) {
            if let Some(t) = self.mix_target.take() {
                t.delete(gl);
            }
            self.mix_target =
                Some(RenderTarget::new(gl, size.0, size.1, SCENE_FORMAT, Sampling::LINEAR_CLAMP)?);
        }
        let Some(target) = self.mix_target.as_ref() else {
            return Err(RenderError::Gl("transition target missing".into()));
        };
        target.bind(gl);
        apply_blend(gl, Blend::None);
        bind_texture_unit(gl, 0, Some(from.tex));
        bind_texture_unit(gl, 1, Some(to.tex));
        let p = &self.mix;
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe {
            gl.use_program(Some(p.program));
            gl.uniform_1_f32(p.loc(0), progress);
            gl.uniform_1_i32(p.loc(1), mode as i32);
            gl.uniform_1_f32(p.loc(2), seed);
            gl.uniform_2_f32(p.loc(3), size.0 as f32, size.1 as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
        bind_texture_unit(gl, 1, None);
        bind_texture_unit(gl, 0, None);
        Ok(SceneRef::of(target))
    }

    /// The last transition mix, while a transition is running.
    pub fn mix_scene(&self) -> Option<SceneRef> {
        self.mix_target.as_ref().map(SceneRef::of)
    }

    /// Release the transition target (when no transition is running).
    pub fn release_mix_target(&mut self, gl: &glow::Context) {
        if let Some(t) = self.mix_target.take() {
            t.delete(gl);
        }
    }

    /// Bloom + composite `scene` into `out` (None = default framebuffer),
    /// with a new grain/dither pattern.
    pub fn composite(
        &mut self,
        gl: &glow::Context,
        scene: SceneRef,
        params: &CompositeParams,
        out: Option<glow::Framebuffer>,
        out_size: (u32, u32),
    ) -> Result<(), RenderError> {
        self.frame = self.frame.wrapping_add(1);
        self.recomposite(gl, scene, params, out, out_size)
    }

    /// Like [`Post::composite`], keeping the previous grain/dither pattern
    /// (re-presenting a frozen frame gives the same pixels).
    pub fn recomposite(
        &mut self,
        gl: &glow::Context,
        scene: SceneRef,
        params: &CompositeParams,
        out: Option<glow::Framebuffer>,
        out_size: (u32, u32),
    ) -> Result<(), RenderError> {
        let bloom = params.post.bloom > 0.0;
        if bloom {
            self.ensure_levels(gl, scene.size)?;
            self.run_bloom(gl, scene);
        }
        let layered = params.transparent || self.background.is_some();
        let backdrop = if layered { params.backdrop.clamp(0.0, 1.0) } else { 0.0 };
        let halo = backdrop > 0.0;
        if halo {
            self.ensure_halo(gl, scene.size)?;
            self.run_halo(gl, scene);
        }
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, out);
            gl.viewport(0, 0, out_size.0 as i32, out_size.1 as i32);
        }
        apply_blend(gl, Blend::None);
        bind_texture_unit(gl, 0, Some(scene.tex));
        bind_texture_unit(gl, 1, if bloom { self.levels.first().map(|l| l.tex) } else { None });
        bind_texture_unit(gl, 2, if halo { self.halo.first().map(|l| l.tex) } else { None });
        bind_texture_unit(gl, 3, self.background.as_ref().map(|b| b.tex));
        let c = &self.composite;
        let pv = &params.post;
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe {
            gl.use_program(Some(c.program));
            // The pyramid sums every level; normalise so `bloom = 1` is a
            // strong but not blown-out glow.
            let bloom_scale = if bloom { pv.bloom * 1.6 / self.levels_planned as f32 } else { 0.0 };
            gl.uniform_1_f32(c.loc(0), bloom_scale);
            gl.uniform_1_f32(c.loc(1), params.opacity.clamp(0.0, 1.0));
            gl.uniform_1_f32(c.loc(2), if params.transparent { 1.0 } else { 0.0 });
            gl.uniform_1_f32(c.loc(3), pv.saturation);
            gl.uniform_1_f32(c.loc(4), pv.vignette);
            gl.uniform_1_f32(c.loc(5), pv.grain);
            gl.uniform_1_f32(c.loc(6), pv.chromatic_aberration);
            gl.uniform_1_f32(c.loc(7), (self.frame % 65_536) as f32);
            gl.uniform_2_f32(c.loc(8), out_size.0 as f32, out_size.1 as f32);
            gl.uniform_1_f32(c.loc(9), if self.halo.is_empty() { 0.0 } else { backdrop });
            let fetch = scene.size == out_size && pv.chromatic_aberration <= 0.0;
            gl.uniform_1_f32(c.loc(13), if fetch { 1.0 } else { 0.0 });
            match &self.background {
                Some(b) => {
                    let (scale, bars) = fit_transform(b.fit, out_size, b.size);
                    gl.uniform_1_f32(c.loc(10), params.background_opacity.clamp(0.0, 1.0).max(1e-6));
                    gl.uniform_4_f32(c.loc(11), scale[0], scale[1], 0.0, 0.0);
                    gl.uniform_1_f32(c.loc(12), if bars { 1.0 } else { 0.0 });
                }
                None => gl.uniform_1_f32(c.loc(10), 0.0),
            }
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.use_program(None);
        }
        bind_texture_unit(gl, 3, None);
        bind_texture_unit(gl, 2, None);
        bind_texture_unit(gl, 1, None);
        bind_texture_unit(gl, 0, None);
        Ok(())
    }

    fn ensure_levels(&mut self, gl: &glow::Context, scene: (u32, u32)) -> Result<(), RenderError> {
        if self.levels_for == scene && !self.levels.is_empty() {
            return Ok(());
        }
        self.delete_levels(gl);
        let ((mut w, mut h), planned) = bloom_plan(scene, self.software);
        for i in 0..planned {
            if i > 0 && (w < 4 || h < 4) {
                break;
            }
            self.levels.push(RenderTarget::new(gl, w, h, SCENE_FORMAT, Sampling::LINEAR_CLAMP)?);
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        self.levels_planned = planned;
        self.levels_for = scene;
        Ok(())
    }

    fn run_bloom(&self, gl: &glow::Context, scene: SceneRef) {
        let draw = |p: &Program, dst: &RenderTarget, src: SceneRef| {
            dst.bind(gl);
            bind_texture_unit(gl, 0, Some(src.tex));
            // SAFETY: crate-wide GL contract (see gl_util).
            unsafe {
                gl.use_program(Some(p.program));
                gl.uniform_2_f32(p.loc(TEXEL), 1.0 / src.size.0 as f32, 1.0 / src.size.1 as f32);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }
        };
        apply_blend(gl, Blend::None);
        let Some(first) = self.levels.first() else { return };
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe {
            gl.use_program(Some(self.prefilter.program));
            gl.uniform_4_f32(
                self.prefilter.loc(THRESHOLD),
                BLOOM_THRESHOLD,
                BLOOM_THRESHOLD - BLOOM_KNEE,
                2.0 * BLOOM_KNEE,
                0.25 / BLOOM_KNEE,
            );
        }
        draw(&self.prefilter, first, scene);
        for i in 1..self.levels.len() {
            draw(&self.down, &self.levels[i], SceneRef::of(&self.levels[i - 1]));
        }
        apply_blend(gl, Blend::Add);
        for i in (0..self.levels.len().saturating_sub(1)).rev() {
            draw(&self.up, &self.levels[i], SceneRef::of(&self.levels[i + 1]));
        }
        apply_blend(gl, Blend::None);
        bind_texture_unit(gl, 0, None);
    }

    fn ensure_halo(&mut self, gl: &glow::Context, scene: (u32, u32)) -> Result<(), RenderError> {
        if self.halo_for == scene && !self.halo.is_empty() {
            return Ok(());
        }
        self.delete_halo(gl);
        let h = HALO_HEIGHT.min((scene.1 / 2).max(1));
        let w = ((u64::from(scene.0) * u64::from(h)) / u64::from(scene.1.max(1))).max(1) as u32;
        for _ in 0..2 {
            self.halo.push(RenderTarget::new(gl, w, h, SCENE_FORMAT, Sampling::LINEAR_CLAMP)?);
        }
        self.halo_for = scene;
        Ok(())
    }

    /// Scene coverage -> small buffer -> two Gaussian blurs (H, V, H, V).
    /// The result is in `self.halo[0]`.
    fn run_halo(&self, gl: &glow::Context, scene: SceneRef) {
        let [a, b] = self.halo.as_slice() else { return };
        apply_blend(gl, Blend::None);
        let pass = |p: &Program, dst: &RenderTarget, src: glow::Texture, step: (f32, f32)| {
            dst.bind(gl);
            bind_texture_unit(gl, 0, Some(src));
            // SAFETY: crate-wide GL contract (see gl_util).
            unsafe {
                gl.use_program(Some(p.program));
                gl.uniform_2_f32(p.loc(1), step.0, step.1);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }
        };
        // The 4x4 taps spread over the block of source pixels behind one halo pixel.
        let block = (scene.size.0 as f32 / a.width as f32, scene.size.1 as f32 / a.height as f32);
        let step = (block.0 / 4.0 / scene.size.0 as f32, block.1 / 4.0 / scene.size.1 as f32);
        pass(&self.halo_cover, a, scene.tex, step);
        let (tx, ty) = (1.0 / a.width as f32, 1.0 / a.height as f32);
        for _ in 0..2 {
            pass(&self.halo_blur, b, a.tex, (tx, 0.0));
            pass(&self.halo_blur, a, b.tex, (0.0, ty));
        }
        bind_texture_unit(gl, 0, None);
    }

    fn delete_halo(&mut self, gl: &glow::Context) {
        for t in self.halo.drain(..) {
            t.delete(gl);
        }
        self.halo_for = (0, 0);
    }

    fn delete_levels(&mut self, gl: &glow::Context) {
        for l in self.levels.drain(..) {
            l.delete(gl);
        }
        self.levels_for = (0, 0);
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        if let Some(b) = self.background.take() {
            // SAFETY: crate-wide GL contract (see gl_util).
            unsafe { gl.delete_texture(b.tex) };
        }
        self.delete_levels(gl);
        self.delete_halo(gl);
        self.release_mix_target(gl);
        for p in [
            &self.prefilter,
            &self.down,
            &self.up,
            &self.mix,
            &self.composite,
            &self.halo_cover,
            &self.halo_blur,
        ] {
            // SAFETY: crate-wide GL contract (see gl_util).
            unsafe { gl.delete_program(p.program) };
        }
    }
}

#[cfg(test)]
mod fit_tests {
    use super::*;

    fn bloom_base(scene: (u32, u32)) -> (u32, u32) {
        bloom_plan(scene, false).0
    }

    #[test]
    fn bloom_base_is_half_up_to_1080_lines() {
        assert_eq!(bloom_base((1920, 1080)), (960, 540));
        assert_eq!(bloom_base((960, 540)), (480, 270));
        assert_eq!(bloom_base((1440, 900)), (720, 450));
        assert_eq!(bloom_base((1, 1)), (1, 1));
        assert_eq!(bloom_base((0, 0)), (1, 1));
        assert_eq!(bloom_plan((1920, 1080), false).1, BLOOM_LEVELS);
    }

    #[test]
    fn software_bloom_starts_smaller_and_reaches_as_far() {
        // A quarter of 1080 lines, one level fewer: the last level is the
        // same size as on the GPU, so the glow reaches as far.
        assert_eq!(bloom_plan((1920, 1080), true), ((480, 270), 4));
        assert_eq!(bloom_plan((1440, 900), true), ((432, 270), 4));
        assert_eq!(bloom_plan((1920, 1080), false), ((960, 540), 5));
        // Small scenes: nothing to save.
        assert_eq!(bloom_plan((960, 540), true), ((480, 270), 5));
        assert_eq!(bloom_plan((384, 216), true), ((192, 108), 5));
        // Very tall scenes are already capped at a quarter.
        assert_eq!(bloom_plan((2880, 1800), true), ((720, 450), 5));
        for scene in [(0, 0), (1, 1), (u32::MAX, u32::MAX), (1, u32::MAX), (u32::MAX, 1), (5000, 4000)] {
            let ((w, h), n) = bloom_plan(scene, true);
            assert!(w >= 1 && h >= 1 && (2..=BLOOM_LEVELS).contains(&n), "{scene:?}");
        }
    }

    #[test]
    fn bloom_base_caps_taller_scenes_at_a_quarter_at_most() {
        // The same 540 lines as 1080p, same aspect ratio.
        assert_eq!(bloom_base((2560, 1440)), (960, 540));
        assert_eq!(bloom_base((3840, 2160)), (960, 540));
        assert_eq!(bloom_base((2880, 1800)), (864, 540));
        assert_eq!(bloom_base((2880, 1736)), (896, 540));
        // Never below a quarter, where the prefilter would skip pixels.
        assert_eq!(bloom_base((7680, 4320)), (1920, 1080));
        assert_eq!(bloom_base((100, 4000)), (25, 1000));
        for scene in
            [(1, 100_000), (100_000, 1), (u32::MAX, u32::MAX), (u32::MAX, 3), (3, u32::MAX), (4097, 2161)]
        {
            let (w, h) = bloom_base(scene);
            assert!(w >= 1 && h >= 1, "{scene:?}");
            assert!(w <= (scene.0 / 2).max(1) && h <= (scene.1 / 2).max(1), "{scene:?} -> {w}x{h}");
            assert!(u64::from(h) * 4 >= u64::from(scene.1), "{scene:?} -> {w}x{h}");
        }
    }

    #[test]
    fn fits_map_the_output_onto_the_image() {
        // A 2:1 output and a square image.
        let ([x, y], bars) = fit_transform(BackgroundFit::Cover, (200, 100), (100, 100));
        assert_eq!(((x, y), bars), ((1.0, 0.5), false), "cover crops top and bottom");
        let ([x, y], bars) = fit_transform(BackgroundFit::Contain, (200, 100), (100, 100));
        assert_eq!(((x, y), bars), ((2.0, 1.0), true), "contain shows bars left and right");
        assert_eq!(fit_transform(BackgroundFit::Stretch, (200, 100), (100, 100)), ([1.0, 1.0], false));
        let ([x, y], bars) = fit_transform(BackgroundFit::Center, (200, 100), (100, 100));
        assert_eq!(((x, y), bars), ((2.0, 1.0), true));
    }
}
