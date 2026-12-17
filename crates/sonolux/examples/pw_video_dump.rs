//! Watch a PipeWire video stream and save its last frame: a stand-in for
//! the Plasma wallpaper in tests of `sonolux wallpaper open`.
//!
//! ```sh
//! cargo run -p sonolux --example pw_video_dump -- TARGET SECONDS OUT.png [nv12]
//! ```
//!
//! With `nv12` it offers only NV12, which Sonolux does not make: a consumer
//! whose format negotiation fails.
//!
//! TARGET is a node id, or `serial:N` for an object serial (as newer
//! KPipeWire connects). Prints the negotiated format and, at the end,
//! `FRAMES n FPS f` (frames per second while frames arrived).

#![allow(clippy::unwrap_used, clippy::expect_used)] // a test tool: a panic is the right failure

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pipewire as pw;
use pw::spa;
use spa::pod::Pod;

#[derive(Default)]
struct Seen {
    size: (u32, u32),
    frames: u32,
    first: Option<Instant>,
    last: Option<Instant>,
    image: Vec<u8>,
    stride: usize,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let target = args.get(1).expect("TARGET (node id or serial:N)").clone();
    let secs: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3.0);
    let out = args.get(3).cloned().unwrap_or_else(|| "frame.png".into());
    let nv12_only = args.get(4).is_some_and(|a| a == "nv12");

    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None).unwrap();
    let context = pw::context::ContextRc::new(&mainloop, None).unwrap();
    let core = context.connect_rc(None).unwrap();
    let mut props = pw::properties::PropertiesBox::new();
    props.insert(*pw::keys::MEDIA_TYPE, "Video");
    props.insert(*pw::keys::MEDIA_CATEGORY, "Capture");
    props.insert(*pw::keys::MEDIA_ROLE, "Screen");
    let node = match target.strip_prefix("serial:") {
        Some(serial) => {
            props.insert("target.object", serial);
            None
        }
        None => Some(target.parse::<u32>().expect("node id")),
    };
    let stream = pw::stream::StreamRc::new(core.clone(), "pw-video-dump", props).unwrap();
    // The callbacks may run on PipeWire's data thread.
    let seen = Arc::new(Mutex::new(Seen::default()));
    let (seen_f, seen_p) = (Arc::clone(&seen), Arc::clone(&seen));
    let _listener = stream
        .add_local_listener_with_user_data(())
        .state_changed(|_, _, old, new| eprintln!("state {old:?} -> {new:?}"))
        .param_changed(move |_, _, id, param| {
            let Some(param) = param else { return };
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let mut info = spa::param::video::VideoInfoRaw::new();
            if info.parse(param).is_ok() {
                println!("FORMAT {:?} {}x{}", info.format(), info.size().width, info.size().height);
                seen_f.lock().unwrap().size = (info.size().width, info.size().height);
            }
        })
        .process(move |stream, _| {
            let Some(mut buffer) = stream.dequeue_buffer() else { return };
            let datas = buffer.datas_mut();
            let Some(d) = datas.first_mut() else { return };
            let (size, offset, stride) =
                (d.chunk().size() as usize, d.chunk().offset() as usize, d.chunk().stride());
            let Some(bytes) = d.data() else { return };
            if size == 0 || offset + size > bytes.len() {
                return;
            }
            let mut s = seen_p.lock().unwrap();
            let now = Instant::now();
            s.first.get_or_insert(now);
            s.last = Some(now);
            s.frames += 1;
            s.image = bytes[offset..offset + size].to_vec();
            s.stride = stride.max(0) as usize;
        })
        .register()
        .unwrap();

    use spa::param::format::{FormatProperties, MediaSubtype, MediaType};
    use spa::param::video::VideoFormat;
    use spa::utils::{Fraction, Rectangle};
    // Like KPipeWire: the formats it can show, any size, any rate.
    let formats = if nv12_only {
        spa::pod::property!(FormatProperties::VideoFormat, Id, VideoFormat::NV12)
    } else {
        spa::pod::property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::RGBx,
            VideoFormat::RGBx,
            VideoFormat::RGBA,
            VideoFormat::BGRx,
            VideoFormat::BGRA
        )
    };
    let object = spa::pod::object!(
        spa::utils::SpaTypes::ObjectParamFormat,
        spa::param::ParamType::EnumFormat,
        spa::pod::property!(FormatProperties::MediaType, Id, MediaType::Video),
        spa::pod::property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        formats,
        spa::pod::property!(
            FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            Rectangle { width: 1920, height: 1080 },
            Rectangle { width: 1, height: 1 },
            Rectangle { width: 16384, height: 16384 }
        ),
        spa::pod::property!(
            FormatProperties::VideoFramerate,
            Choice,
            Range,
            Fraction,
            Fraction { num: 0, denom: 1 },
            Fraction { num: 0, denom: 1 },
            Fraction { num: 1200, denom: 1 }
        ),
    );
    let bytes = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(object),
    )
    .unwrap()
    .0
    .into_inner();
    let mut params = [Pod::from_bytes(&bytes).unwrap()];
    stream
        .connect(
            spa::utils::Direction::Input,
            node,
            pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
            &mut params,
        )
        .unwrap();

    let ml = mainloop.clone();
    let timer = mainloop.loop_().add_timer(move |_| ml.quit());
    let _ = timer.update_timer(Some(Duration::from_secs_f64(secs)), None);
    mainloop.run();

    let s = seen.lock().unwrap();
    let fps = match (s.first, s.last) {
        (Some(a), Some(b)) if s.frames > 1 => f64::from(s.frames - 1) / (b - a).as_secs_f64().max(1e-3),
        _ => 0.0,
    };
    println!("FRAMES {} FPS {fps:.1}", s.frames);
    if s.frames > 0 && s.size.0 > 0 {
        let (w, h) = s.size;
        let stride = if s.stride > 0 { s.stride } else { w as usize * 4 };
        let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
        for row in 0..h as usize {
            let start = row * stride;
            if start + w as usize * 4 > s.image.len() {
                break;
            }
            rgba.extend_from_slice(&s.image[start..start + w as usize * 4]);
        }
        let rows = (rgba.len() / (w as usize * 4)) as u32;
        image::save_buffer(&out, &rgba, w, rows, image::ColorType::Rgba8).unwrap();
        println!("SAVED {out}");
    }
}
