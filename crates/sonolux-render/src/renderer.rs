//! The [`Renderer`]: one per GL surface.

use std::sync::Arc;
use std::time::Duration;

use glow::HasContext;
use sonolux_core::audio::AudioFrame;
use sonolux_core::config::BackgroundFit;
use sonolux_core::preset::{ParamValue, PresetLibrary};

use crate::audio_tex::AudioTextures;
use crate::gl_util::{clear_bound, take_error};
use crate::image::RgbaImage;
use crate::osd::Osd;
use crate::palette::{splitmix, PaletteSelector, PaletteState};
use crate::post::{CompositeParams, MixMode, Post, SceneRef};
use crate::runtime::{FrameCommon, PresetRuntime};
use crate::settings::{PostValues, RenderSettings};
use crate::transition::{Outgoing, Transition};
use crate::ubo::{FrameUbo, FrameUniforms};
use crate::RenderError;

/// Length of palette blends started by [`Renderer::set_palette`], seconds.
const PALETTE_SWITCH_SECS: f32 = 1.5;

/// Cross-fade into the fresh copy of a long-running preset, seconds.
const REFRESH_FADE_SECS: f32 = 4.0;

/// Smoothing time constant of `uMusicRate`, seconds. Analysis ticks and
/// frames are not perfectly aligned; this hides the jitter.
const MUSIC_RATE_TAU: f32 = 0.25;

/// `uMusicRate`: how fast `music_time` advances, in music seconds per
/// second, measured from consecutive frames.
#[derive(Debug, Clone, Copy)]
struct MusicRate {
    previous: Option<f64>,
    rate: f32,
    measured: bool,
}

impl MusicRate {
    const fn new() -> Self {
        Self { previous: None, rate: 1.0, measured: false }
    }

    fn update(&mut self, music_time: f64, delta: f32) -> f32 {
        if delta > 0.0 && music_time.is_finite() {
            if let Some(prev) = self.previous {
                let advanced = music_time - prev;
                // A restarted analyzer jumps back: skip that frame.
                if advanced >= 0.0 {
                    let raw = ((advanced / f64::from(delta)) as f32).min(16.0);
                    let k = if self.measured { 1.0 - (-delta / MUSIC_RATE_TAU).exp() } else { 1.0 };
                    self.rate += (raw - self.rate) * k;
                    self.measured = true;
                }
            }
            self.previous = Some(music_time);
        }
        self.rate
    }
}

/// Per-frame information from the app.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameInfo {
    /// Monotonic time in seconds (any origin). Preset time (`uTime`) is
    /// measured from the first frame a preset renders.
    pub time: f64,
    /// Seconds since the previous frame.
    pub delta: f32,
    /// Output width in pixels.
    pub width: u32,
    /// Output height in pixels.
    pub height: u32,
    /// Global opacity 0..1 (fades the whole output, including bloom).
    pub opacity: f32,
    /// The surface is transparent (desktop overlay): output alpha is
    /// meaningful and premultiplied. When false the output is opaque.
    pub transparent: bool,
    /// Strength 0..1 of a soft dark halo drawn behind the content on
    /// transparent surfaces (keeps glow readable on light wallpapers). 0 = off.
    pub backdrop: f32,
    /// Opacity of the background image (see [`Renderer::set_background`]),
    /// separate from `opacity` so the visuals can fade out over silence
    /// while the image stays.
    pub background_opacity: f32,
}

impl FrameInfo {
    /// Convenience constructor: opaque, full opacity.
    pub fn new(time: f64, delta: f32, width: u32, height: u32) -> Self {
        Self {
            time,
            delta,
            width,
            height,
            opacity: 1.0,
            transparent: false,
            backdrop: 0.0,
            background_opacity: 1.0,
        }
    }
}

/// Renders presets into a GL framebuffer. One renderer per surface; the
/// GL context it was created with must be current whenever it is used.
///
/// GL objects are not released on drop (the context may already be gone);
/// call [`Renderer::destroy`] while the context is current.
pub struct Renderer {
    gl: Arc<glow::Context>,
    library: Arc<PresetLibrary>,
    settings: RenderSettings,
    vao: glow::VertexArray,
    ubo: FrameUbo,
    audio: AudioTextures,
    palette: PaletteState,
    post: Post,
    osd: Osd,
    current: Option<PresetRuntime>,
    outgoing: Option<Outgoing>,
    /// Post values of the last composited frame, while that frame's scene
    /// is still intact (for [`Renderer::present`]).
    last_post: Option<PostValues>,
    /// Internal (render-scale) size of the preset outputs.
    size: (u32, u32),
    music_rate: MusicRate,
    /// A long-session refresh of the current preset failed: do not retry
    /// every frame (cleared by the next `set_preset`).
    refresh_failed: bool,
    rng: u64,
    destroyed: bool,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("preset", &self.current_preset())
            .field("size", &self.size)
            .field("transition", &self.outgoing.as_ref().map(Outgoing::progress))
            .finish_non_exhaustive()
    }
}

impl Renderer {
    /// Create a renderer. The context must be current and support OpenGL 3.3 core.
    pub fn new(
        gl: Arc<glow::Context>,
        library: Arc<PresetLibrary>,
        settings: RenderSettings,
    ) -> Result<Self, RenderError> {
        let version = gl.version();
        if (version.major, version.minor) < (3, 3) || version.is_embedded {
            return Err(RenderError::Gl(format!(
                "OpenGL 3.3 core is required, got {}.{}{}",
                version.major,
                version.minor,
                if version.is_embedded { " ES" } else { "" }
            )));
        }
        let seed = settings.seed.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x5eed, |d| d.as_nanos() as u64)
        });
        // SAFETY: crate-wide GL contract (see gl_util).
        let vao = unsafe { gl.create_vertex_array() }.map_err(RenderError::Gl)?;
        let ubo = FrameUbo::new(&gl)?;
        let audio = AudioTextures::new(&gl)?;
        let post = Post::new(&gl)?;
        let osd = Osd::new(&gl)?;
        let mut palette = PaletteState::new(settings.palette.clone(), splitmix(seed ^ 0xa11e));
        palette.set_selector(settings.palette.clone(), &library, 0.0);
        if let Some(e) = take_error(&gl) {
            tracing::debug!("GL error 0x{e:x} during renderer setup");
        }
        Ok(Self {
            gl,
            library,
            settings,
            vao,
            ubo,
            audio,
            palette,
            post,
            osd,
            current: None,
            outgoing: None,
            last_post: None,
            size: (0, 0),
            music_rate: MusicRate::new(),
            refresh_failed: false,
            rng: seed,
            destroyed: false,
        })
    }

    /// Id of the active preset ("" before the first successful `set_preset`).
    pub fn current_preset(&self) -> &str {
        self.current.as_ref().map_or("", PresetRuntime::id)
    }

    /// The preset library in use.
    pub fn library(&self) -> &Arc<PresetLibrary> {
        &self.library
    }

    /// Replace the library (e.g. after user presets changed on disk). The
    /// active preset keeps running until the next `set_preset`.
    pub fn set_library(&mut self, library: Arc<PresetLibrary>) {
        self.library = library;
    }

    /// Tell the renderer whether its OpenGL context draws on the CPU (Mesa's
    /// llvmpipe): if so it uses cheaper effects where the difference is hard
    /// to see (a smaller bloom pyramid). Off by default.
    pub fn set_software(&mut self, software: bool) {
        self.post.set_software(software);
    }

    /// Current settings.
    pub fn settings(&self) -> &RenderSettings {
        &self.settings
    }

    /// Apply new settings. Render scale and post-processing take effect on
    /// the next frame, a changed palette blends over, and parameter
    /// overrides apply the next time a preset is activated.
    pub fn set_settings(&mut self, settings: RenderSettings) {
        let palette_changed = settings.palette != self.settings.palette;
        self.settings = settings;
        if palette_changed {
            self.palette.set_selector(self.settings.palette.clone(), &self.library, PALETTE_SWITCH_SECS);
        }
        if let Some(cur) = &mut self.current {
            let post = self.settings.resolve_post(&cur.preset().manifest.defaults);
            cur.set_post(post);
        }
    }

    /// Activate a preset. On failure (unknown id, shader errors) the previous
    /// preset keeps running and the error says which file and line failed.
    pub fn set_preset(&mut self, id: &str, transition: Transition) -> Result<(), RenderError> {
        self.check_alive()?;
        let preset =
            self.library.get(id).cloned().ok_or_else(|| RenderError::UnknownPreset(id.to_owned()))?;
        self.rng = splitmix(self.rng);
        let seed = (self.rng >> 40) as f32 / (1u64 << 24) as f32;
        let size = if self.size.0 == 0 { (16, 16) } else { self.size };
        let runtime = PresetRuntime::new(&self.gl, &self.library, preset, &self.settings, size, seed)?;
        let palette_id = runtime.preset().manifest.defaults.palette.clone();
        let secs = transition.duration().as_secs_f32();
        // The new runtime has not drawn anything yet.
        self.last_post = None;
        self.refresh_failed = false;
        match self.current.replace(runtime) {
            Some(previous) if !secs.is_nan() && secs > 0.0 => {
                if let Some(mut old) = self.outgoing.take() {
                    old.runtime.destroy(&self.gl);
                }
                self.rng = splitmix(self.rng);
                self.outgoing = Some(Outgoing {
                    runtime: previous,
                    mode: transition.mix_mode(),
                    duration: secs,
                    elapsed: 0.0,
                    seed: (self.rng >> 40) as f32 / (1u64 << 24) as f32,
                });
            }
            Some(mut previous) => {
                previous.destroy(&self.gl);
                self.finish_transition();
            }
            None => self.finish_transition(),
        }
        self.palette.set_preset_palette(palette_id.as_deref(), &self.library, secs.max(0.0));
        tracing::debug!("preset {id} active");
        Ok(())
    }

    /// Set a parameter of the active preset (coerced and clamped to its range).
    pub fn set_param(&mut self, name: &str, value: ParamValue) -> Result<(), RenderError> {
        self.check_alive()?;
        self.current.as_mut().ok_or(RenderError::NoPreset)?.set_param(name, &value)
    }

    /// Current value of a parameter of the active preset.
    pub fn param(&self, name: &str) -> Option<&ParamValue> {
        self.current.as_ref().and_then(|c| c.param(name))
    }

    /// Current values of every parameter of the active preset, in manifest
    /// order (empty when no preset is active).
    pub fn params(&self) -> Vec<(String, ParamValue)> {
        self.current
            .as_ref()
            .map(|c| c.params().map(|(k, v)| (k.to_owned(), v.clone())).collect())
            .unwrap_or_default()
    }

    /// Choose the palette; the change blends over 1.5 s.
    pub fn set_palette(&mut self, selector: PaletteSelector) {
        self.settings.palette = selector.clone();
        self.palette.set_selector(selector, &self.library, PALETTE_SWITCH_SECS);
    }

    /// The palette selector in effect.
    pub fn palette(&self) -> &PaletteSelector {
        self.palette.selector()
    }

    /// Show `title` (and a smaller `subtitle`) in the bottom-left corner for
    /// `duration`, fading in and out. Does nothing when the `osd` setting is
    /// off. A new message replaces the current one.
    pub fn show_osd(&mut self, title: &str, subtitle: &str, duration: Duration) {
        if self.settings.osd && !self.destroyed {
            self.osd.show(&self.gl, title, subtitle, duration.as_secs_f32());
        }
    }

    /// Remove the on-screen message immediately.
    pub fn hide_osd(&mut self) {
        if !self.destroyed {
            self.osd.hide(&self.gl);
        }
    }

    /// True while an on-screen message is visible.
    pub fn osd_visible(&self) -> bool {
        self.osd.is_active()
    }

    /// True while a preset transition is running.
    pub fn in_transition(&self) -> bool {
        self.outgoing.is_some()
    }

    /// Render one frame into `target` (None = the default framebuffer).
    pub fn render(
        &mut self,
        audio: &AudioFrame,
        info: &FrameInfo,
        target: Option<glow::Framebuffer>,
    ) -> Result<(), RenderError> {
        self.check_alive()?;
        if info.width == 0 || info.height == 0 {
            return Ok(());
        }
        let gl = Arc::clone(&self.gl);
        let gl = &*gl;
        let delta = if info.delta.is_finite() { info.delta.clamp(0.0, 1.0) } else { 0.0 };
        self.reset_state(gl);

        let scale = self.settings.render_scale;
        let scale = if scale.is_finite() { scale.clamp(0.1, 2.0) } else { 1.0 };
        let size = (
            ((info.width as f32 * scale).round() as u32).max(1),
            ((info.height as f32 * scale).round() as u32).max(1),
        );
        if size != self.size {
            self.size = size;
            if let Some(c) = &mut self.current {
                c.resize(gl, size)?;
            }
            if let Some(o) = &mut self.outgoing {
                o.runtime.resize(gl, size)?;
            }
        }

        let f = &audio.features;
        let music_rate = self.music_rate.update(f.music_time, delta);
        self.refresh_if_old(info.time, f.music_time);
        self.palette.update(delta, f.beat_count, &self.library);
        if let Some(lut) = self.palette.take_upload() {
            self.audio.set_palette(gl, lut);
        }
        self.audio.upload(gl, audio, delta);

        let Some(current) = self.current.as_mut() else {
            // SAFETY: crate-wide GL contract (see gl_util).
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, target);
                gl.viewport(0, 0, info.width as i32, info.height as i32);
            }
            clear_bound(gl, [0.0, 0.0, 0.0, if info.transparent { 0.0 } else { 1.0 }]);
            return Ok(());
        };

        let common = FrameCommon {
            time: info.time,
            music_time: f.music_time,
            base: FrameUniforms {
                delta,
                bass: f.bass,
                low_mid: f.low_mid,
                mid: f.mid,
                high_mid: f.high_mid,
                treble: f.treble,
                energy: f.energy,
                beat: f.beat,
                beat_count: f.beat_count as f32,
                onset: f.onset,
                bpm: f.bpm,
                silence: f.silence,
                opacity: info.opacity.clamp(0.0, 1.0),
                history_head: self.audio.history_head(),
                transparent: if info.transparent { 1.0 } else { 0.0 },
                music_rate,
                energy_left: f.energy_left,
                energy_right: f.energy_right,
                balance: f.balance,
                kick: f.kick,
                snare: f.snare,
                hat: f.hat,
                note: f.note,
                note_pitch: f.note_pitch,
                noise: f.noise,
                width: f.width,
                ..FrameUniforms::default()
            },
        };
        self.ubo.begin();
        if let Some(o) = &mut self.outgoing {
            o.runtime.prepare(&common, &mut self.ubo);
        }
        current.prepare(&common, &mut self.ubo);
        self.ubo.upload(gl);

        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe { gl.bind_vertex_array(Some(self.vao)) };
        if let Some(o) = &mut self.outgoing {
            o.runtime.draw(gl, &self.ubo, &self.audio);
        }
        current.draw(gl, &self.ubo, &self.audio);

        let mut post = current.post();
        let scene = match &mut self.outgoing {
            Some(o) => {
                o.elapsed += delta;
                let p = o.progress();
                post = o.runtime.post().lerp(post, p);
                self.post.mix(gl, o.runtime.output(), current.output(), p, o.mode, o.seed)?
            }
            None => SceneRef::of(current.output()),
        };
        let params = CompositeParams {
            post,
            opacity: info.opacity,
            transparent: info.transparent,
            backdrop: info.backdrop,
            background_opacity: info.background_opacity,
        };
        let result = self.post.composite(gl, scene, &params, target, (info.width, info.height));
        self.osd.draw(gl, delta, (info.width, info.height), info.opacity);
        self.last_post = result.is_ok().then_some(post);

        if self.outgoing.as_ref().is_some_and(|o| o.progress() >= 1.0) {
            self.finish_transition();
        }
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe {
            gl.bind_vertex_array(None);
            gl.bind_buffer_base(glow::UNIFORM_BUFFER, crate::ubo::FRAME_BINDING, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
        }
        // glGetError forces a sync on threaded drivers: only when debugging.
        if tracing::enabled!(tracing::Level::DEBUG) {
            if let Some(e) = take_error(gl) {
                tracing::debug!("GL error 0x{e:x} while rendering {}", self.current_preset());
            }
        }
        result
    }

    /// Show the current picture again **without advancing anything**, for
    /// surfaces that must present while paused (a resize, an expose, a
    /// configure, a new output...).
    ///
    /// Re-runs only the final composite of the last rendered frame (bloom,
    /// grading, the same grain pattern, the on-screen message at the same
    /// opacity) into `target`, scaled to `info`'s size: no preset pass runs,
    /// so feedback and simulation buffers, preset time, the audio history
    /// and transitions stay exactly where they were. Only `info.width`,
    /// `info.height`, `info.opacity`, `info.transparent` and `info.backdrop` are used.
    ///
    /// When there is no such frame yet (a new renderer, or a preset
    /// activated since the last frame), this renders one frame from `audio`
    /// instead, so the target never shows undefined contents.
    pub fn present(
        &mut self,
        audio: &AudioFrame,
        info: &FrameInfo,
        target: Option<glow::Framebuffer>,
    ) -> Result<(), RenderError> {
        self.check_alive()?;
        let (Some(post), Some(current)) = (self.last_post, self.current.as_ref()) else {
            return self.render(audio, info, target);
        };
        if info.width == 0 || info.height == 0 {
            return Ok(());
        }
        let gl = Arc::clone(&self.gl);
        let gl = &*gl;
        self.reset_state(gl);
        // During a transition the last frame was the mix of both presets.
        let scene = match (&self.outgoing, self.post.mix_scene()) {
            (Some(_), Some(mix)) => mix,
            _ => SceneRef::of(current.output()),
        };
        let out = (info.width, info.height);
        let params = CompositeParams {
            post,
            opacity: info.opacity,
            transparent: info.transparent,
            backdrop: info.backdrop,
            background_opacity: info.background_opacity,
        };
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe { gl.bind_vertex_array(Some(self.vao)) };
        let result = self.post.recomposite(gl, scene, &params, target, out);
        self.osd.draw(gl, 0.0, out, info.opacity);
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe {
            gl.bind_vertex_array(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
        }
        result
    }

    /// Draw `image` (premultiplied RGBA, top row first) under the visuals,
    /// fitted with `fit`; `None` removes it. The context must be current.
    pub fn set_background(
        &mut self,
        image: Option<&RgbaImage>,
        fit: BackgroundFit,
    ) -> Result<(), RenderError> {
        self.check_alive()?;
        let gl = Arc::clone(&self.gl);
        self.post.set_background(&gl, image, fit)
    }

    /// Change how the background image fills the output.
    pub fn set_background_fit(&mut self, fit: BackgroundFit) {
        self.post.set_background_fit(fit);
    }

    /// Release every GL object. The context must be current. The renderer
    /// cannot be used afterwards (calls return [`RenderError::Destroyed`]).
    pub fn destroy(&mut self) {
        if std::mem::replace(&mut self.destroyed, true) {
            return;
        }
        let gl = Arc::clone(&self.gl);
        if let Some(mut o) = self.outgoing.take() {
            o.runtime.destroy(&gl);
        }
        if let Some(mut c) = self.current.take() {
            c.destroy(&gl);
        }
        self.post.destroy(&gl);
        self.osd.destroy(&gl);
        self.audio.delete(&gl);
        self.ubo.delete(&gl);
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe { gl.delete_vertex_array(self.vao) };
    }

    /// The GL context this renderer draws with.
    pub fn gl(&self) -> &Arc<glow::Context> {
        &self.gl
    }

    /// Read the active preset's HDR output (RGBA f32, bottom row first).
    #[cfg(test)]
    pub(crate) fn read_scene(&self) -> Vec<f32> {
        let Some(cur) = &self.current else { return Vec::new() };
        let t = cur.output();
        let mut data = vec![0.0f32; (t.width * t.height * 4) as usize];
        // SAFETY: test-only readback; `data` holds width * height RGBA f32.
        unsafe {
            self.gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(t.fbo));
            self.gl.read_pixels(
                0,
                0,
                t.width as i32,
                t.height as i32,
                glow::RGBA,
                glow::FLOAT,
                glow::PixelPackData::Slice(Some(bytemuck::cast_slice_mut(&mut data))),
            );
            self.gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
        }
        data
    }

    /// Keep f32 preset time precise in very long sessions: once the active
    /// preset's `uTime` or `uMusicTime` passes `settings.refresh_after`,
    /// cross-fade into a fresh copy of it (same parameters, post values and
    /// `uSeed`), whose times start again at 0.
    fn refresh_if_old(&mut self, time: f64, music_time: f64) {
        let limit = self.settings.refresh_after.as_secs_f64();
        let Some(cur) = &self.current else { return };
        if limit <= 0.0 || self.outgoing.is_some() || self.refresh_failed || cur.age(time, music_time) < limit
        {
            return;
        }
        let size = if self.size.0 == 0 { (16, 16) } else { self.size };
        let fresh = PresetRuntime::new(
            &self.gl,
            &self.library,
            Arc::clone(cur.preset()),
            &self.settings,
            size,
            cur.seed(),
        );
        let mut fresh = match fresh {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!("cannot refresh long-running preset {}: {e}", cur.id());
                self.refresh_failed = true;
                return;
            }
        };
        for (name, value) in cur.params() {
            // Same spec, so the current values are valid for the copy.
            let _ = fresh.set_param(name, value);
        }
        fresh.set_post(cur.post());
        tracing::info!("refreshing long-running preset {} (keeps f32 time precise)", cur.id());
        if let Some(previous) = self.current.replace(fresh) {
            self.rng = splitmix(self.rng);
            self.outgoing = Some(Outgoing {
                runtime: previous,
                mode: MixMode::Crossfade,
                duration: REFRESH_FADE_SECS,
                elapsed: 0.0,
                seed: (self.rng >> 40) as f32 / (1u64 << 24) as f32,
            });
        }
        // The fresh copy has not drawn yet.
        self.last_post = None;
    }

    fn finish_transition(&mut self) {
        if let Some(mut o) = self.outgoing.take() {
            o.runtime.destroy(&self.gl);
        }
        self.post.release_mix_target(&self.gl);
    }

    fn check_alive(&self) -> Result<(), RenderError> {
        if self.destroyed {
            Err(RenderError::Destroyed)
        } else {
            Ok(())
        }
    }

    /// Put fixed-function state into the configuration the passes assume,
    /// whatever the platform or a GUI toolkit left behind.
    fn reset_state(&self, gl: &glow::Context) {
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::STENCIL_TEST);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::BLEND);
            gl.disable(glow::FRAMEBUFFER_SRGB);
            gl.disable(glow::PROGRAM_POINT_SIZE);
            gl.color_mask(true, true, true, true);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        if !self.destroyed {
            tracing::debug!(
                "Renderer dropped without destroy(); GL objects leak until the context is destroyed"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MusicRate;

    #[test]
    fn music_rate_follows_music_time() {
        let mut r = MusicRate::new();
        assert_eq!(r.update(10.0, 1.0 / 60.0), 1.0, "unknown until two frames");
        let mut t = 10.0;
        for _ in 0..240 {
            t += 1.5 / 60.0;
            r.update(t, 1.0 / 60.0);
        }
        assert!((r.update(t + 1.5 / 60.0, 1.0 / 60.0) - 1.5).abs() < 1e-3);
        // Jitter (an analysis tick landing on every other frame) averages out.
        let mut t = 0.0;
        let mut r = MusicRate::new();
        let mut rate = 0.0;
        for i in 0..600 {
            if i % 2 == 0 {
                t += 2.0 * 0.5 / 60.0;
            }
            rate = r.update(t, 1.0 / 60.0);
        }
        assert!((rate - 0.5).abs() < 0.05, "{rate}");
        // Paused frames (delta 0) and a restarted analyzer change nothing.
        let before = r.update(t, 0.0);
        assert_eq!(r.update(t - 100.0, 1.0 / 60.0), before);
    }
}
