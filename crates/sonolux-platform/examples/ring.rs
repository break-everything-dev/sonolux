//! Renderer-independent demo and test client for `sonolux-platform`: an
//! animated soft gradient ring drawn with raw glow (premultiplied alpha on
//! transparent surfaces). Logs every platform event as `EVENT ...` lines.
//!
//! ```text
//! cargo run -p sonolux-platform --example ring -- --mode desktop --anchor bottom --height 35%
//! cargo run -p sonolux-platform --example ring -- --mode window --seconds 10
//! ```
//!
//! Options: `--mode desktop|window|fullscreen`, `--output NAME|all|primary`,
//! `--layer background|bottom|top|overlay`, `--anchor ...`, `--width D`,
//! `--height D`, `--margin T,R,B,L`, `--x11-type auto|desktop|normal-below|dock|override-redirect`,
//! `--backend auto|layer-shell|x11|wayland`, `--fps N`, `--no-click-through`,
//! `--seconds S` (quit after S), `--idle-after S` (return Idle after S seconds,
//! to check idle CPU), `--expect-desktop`.
//! Keys (window/full-screen): F / F11 toggle full-screen, Escape leaves
//! full-screen or quits, Q quits.

use std::collections::HashMap;
use std::io::IsTerminal;
use std::time::{Duration, Instant};

use sonolux_core::config::{Anchor, Dimension, InstanceConfig, Layer, Mode, X11WindowType};
use sonolux_platform::glow::{self, HasContext};
use sonolux_platform::*;

const VS: &str = r#"
out vec2 uv;
void main() {
    // Full-screen triangle from the vertex id; no vertex buffer needed.
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

const FS: &str = r#"
in vec2 uv;
out vec4 color;
uniform float t;
uniform vec2 res;
uniform float opaque_bg;
vec3 hue(float h) {
    return clamp(abs(mod(h * 6.0 + vec3(0.0, 4.0, 2.0), 6.0) - 3.0) - 1.0, 0.0, 1.0);
}
void main() {
    vec2 p = (uv - 0.5) * res / min(res.x, res.y);
    float r = length(p);
    float a = atan(p.y, p.x);
    float radius = 0.32 + 0.05 * sin(t * 2.1) + 0.02 * sin(a * 5.0 + t * 3.0);
    float ring = exp(-pow((r - radius) / 0.045, 2.0));
    float glow = 0.35 * exp(-pow((r - radius) / 0.16, 2.0));
    float alpha = clamp(ring + glow, 0.0, 1.0);
    vec3 c = hue(fract(a / 6.2831853 + t * 0.07)) * 0.8 + 0.2;
    vec3 bg = vec3(0.02, 0.02, 0.05);
    // Premultiplied output; opaque surfaces blend over a dark background.
    color = mix(vec4(c * alpha, alpha), vec4(mix(bg, c, alpha), 1.0), opaque_bg);
}
"#;

struct Gfx {
    program: glow::Program,
    vao: glow::VertexArray,
    u_t: Option<glow::UniformLocation>,
    u_res: Option<glow::UniformLocation>,
    u_opaque: Option<glow::UniformLocation>,
}

struct SurfaceState {
    gfx: Gfx,
    mode: Mode,
    frames: u32,
    last_report: Instant,
}

struct Demo {
    instance: InstanceConfig,
    /// Outputs that already have a desktop surface (hotplug demo).
    covered: Vec<Option<String>>,
    start: Instant,
    seconds: Option<f64>,
    idle_after: Option<f64>,
    surfaces: HashMap<SurfaceId, SurfaceState>,
    proxy: Option<PlatformProxy<()>>,
    idle_ticks: u32,
}

fn compile(gl: &glow::Context, api: GlApi) -> Result<Gfx, String> {
    let header = match api {
        GlApi::Gl => "#version 330 core\n",
        other => return Err(format!("unsupported GL API {other:?}")),
    };
    // SAFETY: called with the surface's context current; every object is
    // created and used on that context.
    unsafe {
        let program = gl.create_program()?;
        for (kind, src) in [(glow::VERTEX_SHADER, VS), (glow::FRAGMENT_SHADER, FS)] {
            let sh = gl.create_shader(kind)?;
            gl.shader_source(sh, &format!("{header}{src}"));
            gl.compile_shader(sh);
            if !gl.get_shader_compile_status(sh) {
                return Err(gl.get_shader_info_log(sh));
            }
            gl.attach_shader(program, sh);
            gl.delete_shader(sh);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }
        let vao = gl.create_vertex_array()?;
        Ok(Gfx {
            u_t: gl.get_uniform_location(program, "t"),
            u_res: gl.get_uniform_location(program, "res"),
            u_opaque: gl.get_uniform_location(program, "opaque_bg"),
            program,
            vao,
        })
    }
}

impl AppHandler<()> for Demo {
    fn started(&mut self, proxy: &PlatformProxy<()>) {
        println!("EVENT started");
        self.proxy = Some(proxy.clone());
    }

    fn surface_ready(&mut self, ctx: &mut SurfaceContext<'_>) {
        println!(
            "EVENT ready id={} size={} scale={} mode={:?} transparent={} output={} instance={} gl={:?}",
            ctx.id().get(),
            ctx.size(),
            ctx.scale(),
            ctx.mode(),
            ctx.transparent(),
            ctx.output().unwrap_or("-"),
            ctx.instance(),
            ctx.gl_api(),
        );
        match compile(ctx.gl(), ctx.gl_api()) {
            Ok(gfx) => {
                self.surfaces.insert(
                    ctx.id(),
                    SurfaceState { gfx, mode: ctx.mode(), frames: 0, last_report: Instant::now() },
                );
            }
            Err(e) => eprintln!("shader error: {e}"),
        }
    }

    fn surface_resized(&mut self, id: SurfaceId, size: Size) {
        println!("EVENT resized id={} size={size}", id.get());
    }

    fn surface_closed(&mut self, id: SurfaceId) {
        println!("EVENT closed id={}", id.get());
        self.surfaces.remove(&id);
    }

    fn draw(&mut self, ctx: &mut SurfaceContext<'_>, now: Instant) -> DrawResult {
        let t = now.duration_since(self.start).as_secs_f64();
        if let (Some(limit), Some(proxy)) = (self.seconds, &self.proxy) {
            if t > limit {
                let _ = proxy.quit();
            }
        }
        let Some(st) = self.surfaces.get_mut(&ctx.id()) else {
            // Nothing to draw (the shaders failed): still present a defined frame.
            ctx.clear();
            return DrawResult::Continue;
        };
        let gl = ctx.gl();
        let size = ctx.size();
        // SAFETY: the surface's context is current during draw.
        unsafe {
            gl.viewport(0, 0, size.width as i32, size.height as i32);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.use_program(Some(st.gfx.program));
            gl.uniform_1_f32(st.gfx.u_t.as_ref(), t as f32);
            gl.uniform_2_f32(st.gfx.u_res.as_ref(), size.width as f32, size.height as f32);
            gl.uniform_1_f32(st.gfx.u_opaque.as_ref(), if ctx.transparent() { 0.0 } else { 1.0 });
            gl.bind_vertex_array(Some(st.gfx.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
        st.mode = ctx.mode();
        st.frames += 1;
        let since = now.duration_since(st.last_report);
        if since >= Duration::from_secs(2) {
            println!("EVENT fps id={} fps={:.1}", ctx.id().get(), f64::from(st.frames) / since.as_secs_f64());
            st.frames = 0;
            st.last_report = now;
        }
        if self.idle_after.is_some_and(|s| t > s) {
            println!("EVENT idle id={}", ctx.id().get());
            return DrawResult::Idle;
        }
        DrawResult::Continue
    }

    fn key(&mut self, id: SurfaceId, key: Key, proxy: &PlatformProxy<()>) {
        println!("EVENT key id={} key={key:?}", id.get());
        let fullscreen = self.surfaces.get(&id).is_some_and(|s| s.mode == Mode::Fullscreen);
        match key {
            Key::F | Key::F11 => {
                let _ = proxy.set_fullscreen(id, !fullscreen);
            }
            Key::Escape if fullscreen => {
                let _ = proxy.set_fullscreen(id, false);
            }
            Key::Escape | Key::Q => {
                let _ = proxy.quit();
            }
            _ => {}
        }
    }

    fn user_event(&mut self, _event: (), _proxy: &PlatformProxy<()>) {}

    fn idle_tick(&mut self, now: Instant) -> DrawResult {
        self.idle_ticks += 1;
        let t = now.duration_since(self.start).as_secs_f64();
        if self.idle_ticks % 4 == 1 {
            println!("EVENT idle_tick n={} t={t:.2}", self.idle_ticks);
        }
        if let (Some(limit), Some(proxy)) = (self.seconds, &self.proxy) {
            if t > limit {
                let _ = proxy.quit();
            }
        }
        DrawResult::Idle
    }

    fn occlusion_changed(&mut self, id: SurfaceId, occluded: bool) {
        println!("EVENT occlusion id={} occluded={occluded}", id.get());
    }

    fn outputs_changed(&mut self, outputs: &[OutputInfo], proxy: &PlatformProxy<()>) {
        let names: Vec<&str> = outputs.iter().map(|o| o.name.as_str()).collect();
        println!("EVENT outputs {}", names.join(","));
        // What an app does on hotplug: cover new outputs (desktop mode).
        if self.instance.mode == Mode::Desktop {
            for spec in SurfaceSpec::for_instance(&self.instance, outputs) {
                if !self.covered.contains(&spec.output) {
                    self.covered.push(spec.output.clone());
                    match proxy.create_surface(spec) {
                        Ok(id) => println!("EVENT create id={}", id.get()),
                        Err(e) => eprintln!("cannot create surface: {e}"),
                    }
                }
            }
        }
        self.covered.retain(|o| o.as_ref().is_none_or(|n| names.contains(&n.as_str())));
    }

    fn fullscreen_changed(&mut self, id: SurfaceId, fullscreen: bool) {
        println!("EVENT fullscreen id={} fullscreen={fullscreen}", id.get());
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.mode = if fullscreen { Mode::Fullscreen } else { Mode::Window };
        }
    }
}

fn parse<T: cli::FromArg>(v: &str, what: &str) -> T {
    T::from_arg(v).unwrap_or_else(|| {
        eprintln!("invalid {what}: {v}");
        std::process::exit(2)
    })
}

/// Tiny argument parsing for enums, without pulling in an argument parser.
mod cli {
    use super::*;
    pub trait FromArg: Sized {
        fn from_arg(s: &str) -> Option<Self>;
    }
    impl FromArg for Mode {
        fn from_arg(s: &str) -> Option<Self> {
            Some(match s {
                "desktop" => Mode::Desktop,
                "window" => Mode::Window,
                "fullscreen" => Mode::Fullscreen,
                _ => return None,
            })
        }
    }
    impl FromArg for Layer {
        fn from_arg(s: &str) -> Option<Self> {
            Some(match s {
                "background" => Layer::Background,
                "bottom" => Layer::Bottom,
                "top" => Layer::Top,
                "overlay" => Layer::Overlay,
                _ => return None,
            })
        }
    }
    impl FromArg for Anchor {
        fn from_arg(s: &str) -> Option<Self> {
            Some(match s {
                "fill" => Anchor::Fill,
                "top" => Anchor::Top,
                "bottom" => Anchor::Bottom,
                "left" => Anchor::Left,
                "right" => Anchor::Right,
                "center" => Anchor::Center,
                "top-left" => Anchor::TopLeft,
                "top-right" => Anchor::TopRight,
                "bottom-left" => Anchor::BottomLeft,
                "bottom-right" => Anchor::BottomRight,
                _ => return None,
            })
        }
    }
    impl FromArg for X11WindowType {
        fn from_arg(s: &str) -> Option<Self> {
            Some(match s {
                "auto" => X11WindowType::Auto,
                "desktop" => X11WindowType::Desktop,
                "normal-below" => X11WindowType::NormalBelow,
                "dock" => X11WindowType::Dock,
                "override-redirect" => X11WindowType::OverrideRedirect,
                _ => return None,
            })
        }
    }
    impl FromArg for Dimension {
        fn from_arg(s: &str) -> Option<Self> {
            s.parse().ok()
        }
    }
    impl FromArg for BackendChoice {
        fn from_arg(s: &str) -> Option<Self> {
            s.parse().ok()
        }
    }
    impl FromArg for f64 {
        fn from_arg(s: &str) -> Option<Self> {
            s.parse().ok()
        }
    }
    impl FromArg for u32 {
        fn from_arg(s: &str) -> Option<Self> {
            s.parse().ok()
        }
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .init();

    let mut inst = InstanceConfig { name: "demo".into(), ..InstanceConfig::default() };
    let mut opts = PlatformOptions::default();
    let mut seconds = None;
    let mut idle_after = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().unwrap_or_else(|| panic!("{a} needs a value"));
        match a.as_str() {
            "--mode" => inst.mode = parse(&val(), "mode"),
            "--output" => inst.output = val(),
            "--layer" => inst.layer = parse(&val(), "layer"),
            "--anchor" => inst.anchor = parse(&val(), "anchor"),
            "--width" => inst.width = parse(&val(), "width"),
            "--height" => inst.height = parse(&val(), "height"),
            "--margin" => {
                let v: Vec<i32> = val().split(',').filter_map(|x| x.trim().parse().ok()).collect();
                if let [t, r, b, l] = v[..] {
                    inst.margin = [t, r, b, l];
                }
            }
            "--x11-type" => inst.x11_window_type = parse(&val(), "x11 window type"),
            "--backend" => opts.backend = parse(&val(), "backend"),
            "--fps" => opts.fps = parse(&val(), "fps"),
            "--seconds" => seconds = Some(parse(&val(), "seconds")),
            "--idle-after" => idle_after = Some(parse(&val(), "seconds")),
            "--no-click-through" => inst.click_through = false,
            "--expect-desktop" => opts.expect_desktop = true,
            other => {
                eprintln!("unknown option {other}");
                std::process::exit(2);
            }
        }
    }
    let env = detect_environment();
    eprintln!("{env}");
    let outputs = list_outputs().unwrap_or_else(|e| {
        eprintln!("cannot list outputs: {e}");
        Vec::new()
    });
    for o in &outputs {
        println!(
            "EVENT output name={} pos={},{} size={}x{} scale={} primary={}",
            o.name, o.x, o.y, o.width, o.height, o.scale, o.primary
        );
    }
    let specs = SurfaceSpec::for_instance(&inst, &outputs);
    let demo = Demo {
        covered: specs.iter().map(|s| s.output.clone()).collect(),
        instance: inst.clone(),
        start: Instant::now(),
        seconds,
        idle_after,
        surfaces: HashMap::new(),
        proxy: None,
        idle_ticks: 0,
    };
    if let Err(e) = run(specs, opts, demo) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
    println!("EVENT exit");
}
