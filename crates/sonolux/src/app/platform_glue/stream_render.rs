//! The thread that draws stream instances.
//!
//! Each stream has an [`OfflineRenderer`] with its own EGL context, made
//! current only on this thread: the main thread's window contexts (EGL or
//! GLX) are never disturbed, and a slow frame never holds up the windows.
//! The main thread decides what to show (the same reconciliation as for
//! windows, as a list of [`Op`]s) and when to draw; finished frames go
//! straight to the PipeWire [`crate::stream::Hub`].

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use sonolux_core::audio::AudioFrame;
use sonolux_core::config::BackgroundFit;
use sonolux_core::preset::{ParamValue, PresetLibrary};
use sonolux_render::{FrameInfo, OfflineRenderer, PaletteSelector, RenderSettings, RgbaImage, Transition};

use crate::background::Loaded;
use crate::stream::FrameSink;

/// A change to what a stream's renderer shows.
#[derive(Debug, Clone)]
pub enum Op {
    Library(Arc<PresetLibrary>),
    Settings(RenderSettings),
    /// Load a preset; the result comes back as [`Done::Preset`] with `serial`.
    Preset {
        id: String,
        transition: Transition,
        serial: u64,
    },
    Param(String, ParamValue),
    Palette(PaletteSelector),
    Background(Option<Arc<Loaded>>, BackgroundFit),
    BackgroundFit(BackgroundFit),
}

/// One frame to draw.
#[derive(Debug)]
pub struct Draw {
    pub audio: AudioFrame,
    pub info: FrameInfo,
    /// Show the last frame again without advancing (paused).
    pub frozen: bool,
    /// RGBA buffer of the stream's size to draw into.
    pub buffer: Vec<u8>,
}

enum Job {
    Create { key: String, size: (u32, u32), library: Arc<PresetLibrary>, settings: RenderSettings },
    Resize { key: String, size: (u32, u32) },
    Remove(String),
    Work { key: String, ops: Vec<Op>, draw: Option<Draw> },
}

/// What the render thread reports to the main thread.
#[derive(Debug)]
pub enum Done {
    /// The renderer for `key` exists, or could not be created.
    Created { key: String, result: Result<(), String> },
    /// Preset `id`, asked for with `serial`, loaded (or not); `showing` is
    /// the preset on screen now.
    Preset { key: String, id: String, serial: u64, error: Option<String>, showing: String },
    /// A draw finished: the frame went to `sink` (`Ok`), or drawing failed.
    Drawn { key: String, result: Result<(), String> },
}

/// The render thread. Dropping it ends the thread after its queued jobs.
pub struct StreamRenderer {
    jobs: Option<Sender<Job>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for StreamRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamRenderer").finish_non_exhaustive()
    }
}

impl StreamRenderer {
    /// Start the thread; `report` delivers [`Done`] to the main thread.
    pub fn spawn(sink: FrameSink, report: impl Fn(Done) -> bool + Send + 'static) -> Result<Self, String> {
        let (jobs, rx) = channel();
        let thread = std::thread::Builder::new()
            .name("sonolux-stream-render".into())
            .spawn(move || run(&rx, &sink, &report))
            .map_err(|e| format!("cannot start the stream render thread: {e}"))?;
        Ok(Self { jobs: Some(jobs), thread: Some(thread) })
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }

    /// Create the renderer of stream `key`; [`Done::Created`] follows.
    pub fn create(&self, key: &str, size: (u32, u32), library: Arc<PresetLibrary>, settings: RenderSettings) {
        self.send(Job::Create { key: key.to_owned(), size, library, settings });
    }

    /// Change the frame size of stream `key`.
    pub fn resize(&self, key: &str, size: (u32, u32)) {
        self.send(Job::Resize { key: key.to_owned(), size });
    }

    /// Drop the renderer of stream `key`.
    pub fn remove(&self, key: &str) {
        self.send(Job::Remove(key.to_owned()));
    }

    /// Apply `ops` and, with `draw`, draw a frame; a draw ends with [`Done::Drawn`].
    pub fn work(&self, key: &str, ops: Vec<Op>, draw: Option<Draw>) {
        if ops.is_empty() && draw.is_none() {
            return;
        }
        self.send(Job::Work { key: key.to_owned(), ops, draw });
    }
}

impl Drop for StreamRenderer {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(jobs: &Receiver<Job>, sink: &FrameSink, report: &dyn Fn(Done) -> bool) {
    let mut renderers: HashMap<String, OfflineRenderer> = HashMap::new();
    while let Ok(job) = jobs.recv() {
        match job {
            Job::Create { key, size, library, settings } => {
                renderers.remove(&key);
                let result =
                    OfflineRenderer::new(size.0, size.1, library, settings).map_err(|e| e.to_string());
                let result = result.map(|mut r| {
                    // Cheaper effects when this context draws on the CPU.
                    if let Ok((renderer, _)) = r.renderer_info() {
                        r.renderer().set_software(sonolux_core::graphics::is_software_renderer(&renderer));
                    }
                    renderers.insert(key.clone(), r);
                });
                report(Done::Created { key, result });
            }
            Job::Resize { key, size } => {
                if let Some(r) = renderers.get_mut(&key) {
                    if let Err(e) = r.resize(size.0, size.1) {
                        tracing::warn!("stream {key:?}: cannot resize to {}x{}: {e}", size.0, size.1);
                    }
                }
            }
            Job::Remove(key) => {
                renderers.remove(&key);
            }
            Job::Work { key, ops, draw } => {
                let Some(r) = renderers.get_mut(&key) else {
                    if draw.is_some() {
                        report(Done::Drawn { key, result: Err("no renderer".into()) });
                    }
                    continue;
                };
                if let Err(e) = r.make_current() {
                    if draw.is_some() {
                        report(Done::Drawn { key, result: Err(e.to_string()) });
                    }
                    continue;
                }
                let mut new_preset = false;
                for op in ops {
                    new_preset |= matches!(op, Op::Preset { .. });
                    apply(&key, r, op, report);
                }
                // Drivers compile shaders at their first draw, which can take
                // a second or more: do it now, not when a viewer is waiting.
                if new_preset && draw.is_none() {
                    let info = FrameInfo::new(0.0, 1.0 / 30.0, 0, 0);
                    if let Err(e) = r.render(&AudioFrame::silent(), &info) {
                        tracing::debug!("stream {key:?}: {e}");
                    }
                }
                let Some(draw) = draw else { continue };
                let (w, h) = r.size();
                let mut image = RgbaImage { width: w, height: h, data: draw.buffer };
                image.data.resize(w as usize * h as usize * 4, 0);
                let started = std::time::Instant::now();
                let result = if draw.frozen {
                    r.present(&draw.audio, &draw.info).and_then(|()| r.read_image(&mut image))
                } else {
                    r.render_frame_into(&draw.audio, &draw.info, &mut image)
                };
                let result = result.map(|()| sink(&key, image.data)).map_err(|e| e.to_string());
                tracing::trace!("stream {key:?}: drawn in {:?}", started.elapsed());
                report(Done::Drawn { key, result });
            }
        }
    }
}

fn apply(key: &str, r: &mut OfflineRenderer, op: Op, report: &dyn Fn(Done) -> bool) {
    let renderer = r.renderer();
    match op {
        Op::Library(library) => renderer.set_library(library),
        Op::Settings(settings) => renderer.set_settings(settings),
        Op::Preset { id, transition, serial } => {
            let error = renderer.set_preset(&id, transition).err().map(|e| e.to_string());
            let showing = renderer.current_preset().to_owned();
            report(Done::Preset { key: key.to_owned(), id, serial, error, showing });
        }
        Op::Param(name, value) => {
            if let Err(e) = renderer.set_param(&name, value) {
                tracing::debug!("stream {key:?}: {e}");
            }
        }
        Op::Palette(selector) => renderer.set_palette(selector),
        Op::Background(picture, fit) => {
            if let Err(e) = renderer.set_background(picture.as_ref().map(|p| &p.image), fit) {
                tracing::warn!("stream {key:?}: cannot show the background picture: {e}");
            }
        }
        Op::BackgroundFit(fit) => renderer.set_background_fit(fit),
    }
}
