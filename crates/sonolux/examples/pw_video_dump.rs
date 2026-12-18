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
//! `FRAMES n FPS f` (frames per second while frames arrived), the buffer
//! layouts seen (`BUFFER MemFd mapoffset 0`), and `KPIPEWIRE-VIEW same n
//! differs m`: for shared-memory (MemFd) buffers, whether reading the frame
//! as KPipeWire 6 does (mapping the file from offset 0 and ignoring
//! `mapoffset`) gives the real frame.
//!
//! Buffers are asked for as KPipeWire 6 asks: MemFd or MemPtr, two to
//! sixteen, with a header and a cursor metadata area, not mapped by PipeWire
//! (so MemFd buffers arrive as files to map).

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
    layouts: std::collections::BTreeSet<(String, u32)>,
    kpipewire_same: u32,
    kpipewire_differs: u32,
}

/// Map a MemFd buffer's file from offset 0, as KPipeWire 6 does, and return
/// the frame at `start..start + len` and whether KPipeWire's view (the first
/// `len` bytes) is the same.
fn read_memfd(fd: i32, map_len: usize, start: usize, len: usize) -> Option<(Vec<u8>, bool)> {
    if start + len > map_len {
        return None;
    }
    // SAFETY: a read-only private mapping of a descriptor PipeWire gave us.
    let map = unsafe { libc::mmap(std::ptr::null_mut(), map_len, libc::PROT_READ, libc::MAP_PRIVATE, fd, 0) };
    if map == libc::MAP_FAILED {
        return None;
    }
    // SAFETY: `map` holds `map_len` readable bytes.
    let file = unsafe { std::slice::from_raw_parts(map.cast::<u8>(), map_len) };
    let result = (file[start..start + len].to_vec(), file[..len] == file[start..start + len]);
    // SAFETY: the mapping made above.
    unsafe { libc::munmap(map, map_len) };
    Some(result)
}

/// KPipeWire 6's metadata request: a header, and room for a 64x64 cursor.
fn meta_params() -> [Vec<u8>; 2] {
    use spa::pod::{ChoiceValue, Object, Property, Value};
    use spa::utils::{Choice, ChoiceEnum, ChoiceFlags, Id};
    let cursor = |side: i32| {
        (std::mem::size_of::<spa::sys::spa_meta_cursor>() + std::mem::size_of::<spa::sys::spa_meta_bitmap>())
            as i32
            + side * side * 4
    };
    let meta = |kind: u32, size: Value| {
        let object = Object {
            type_: spa::sys::SPA_TYPE_OBJECT_ParamMeta,
            id: spa::sys::SPA_PARAM_Meta,
            properties: vec![
                Property::new(spa::sys::SPA_PARAM_META_type, Value::Id(Id(kind))),
                Property::new(spa::sys::SPA_PARAM_META_size, size),
            ],
        };
        spa::pod::serialize::PodSerializer::serialize(
            std::io::Cursor::new(Vec::new()),
            &Value::Object(object),
        )
        .unwrap()
        .0
        .into_inner()
    };
    [
        meta(spa::sys::SPA_META_Header, Value::Int(std::mem::size_of::<spa::sys::spa_meta_header>() as i32)),
        meta(
            spa::sys::SPA_META_Cursor,
            Value::Choice(ChoiceValue::Int(Choice(
                ChoiceFlags::empty(),
                ChoiceEnum::Range { default: cursor(64), min: cursor(1), max: cursor(1024) },
            ))),
        ),
    ]
}

/// KPipeWire 6's buffer request: 3 (2 to 16) buffers, MemFd or MemPtr.
fn buffers_param() -> Vec<u8> {
    use spa::pod::{ChoiceValue, Object, Property, Value};
    use spa::utils::{Choice, ChoiceEnum, ChoiceFlags};
    let object = Object {
        type_: spa::sys::SPA_TYPE_OBJECT_ParamBuffers,
        id: spa::sys::SPA_PARAM_Buffers,
        properties: vec![
            Property::new(
                spa::sys::SPA_PARAM_BUFFERS_buffers,
                Value::Choice(ChoiceValue::Int(Choice(
                    ChoiceFlags::empty(),
                    ChoiceEnum::Range { default: 3, min: 2, max: 16 },
                ))),
            ),
            Property::new(spa::sys::SPA_PARAM_BUFFERS_align, Value::Int(16)),
            Property::new(
                spa::sys::SPA_PARAM_BUFFERS_dataType,
                Value::Choice(ChoiceValue::Int(Choice(
                    ChoiceFlags::empty(),
                    ChoiceEnum::Flags {
                        default: (1 << spa::sys::SPA_DATA_MemFd) | (1 << spa::sys::SPA_DATA_MemPtr),
                        flags: vec![],
                    },
                ))),
            ),
        ],
    };
    spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &Value::Object(object))
        .unwrap()
        .0
        .into_inner()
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
        .param_changed(move |stream, _, id, param| {
            let Some(param) = param else { return };
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let mut info = spa::param::video::VideoInfoRaw::new();
            if info.parse(param).is_ok() {
                println!("FORMAT {:?} {}x{}", info.format(), info.size().width, info.size().height);
                seen_f.lock().unwrap().size = (info.size().width, info.size().height);
            }
            let bytes = buffers_param();
            let [header, cursor] = meta_params();
            let _ = stream.update_params(&mut [
                Pod::from_bytes(&bytes).unwrap(),
                Pod::from_bytes(&header).unwrap(),
                Pod::from_bytes(&cursor).unwrap(),
            ]);
        })
        .process(move |stream, _| {
            let Some(mut buffer) = stream.dequeue_buffer() else { return };
            let datas = buffer.datas_mut();
            let Some(d) = datas.first_mut() else { return };
            let (size, offset, stride) =
                (d.chunk().size() as usize, d.chunk().offset() as usize, d.chunk().stride());
            let kind = format!("{:?}", d.type_());
            let raw = d.as_raw();
            let mapoffset = raw.mapoffset as usize;
            // The real frame, and (MemFd) what KPipeWire 6 shows: the file
            // from offset 0, ignoring `mapoffset` and the chunk's offset.
            if size == 0 {
                return;
            }
            let (frame, kpipewire) = if raw.type_ == spa::sys::SPA_DATA_MemFd {
                let Some((frame, same)) =
                    read_memfd(raw.fd as i32, raw.maxsize as usize + mapoffset, mapoffset + offset, size)
                else {
                    return;
                };
                (frame, Some(same))
            } else {
                let Some(bytes) = d.data() else { return };
                if offset + size > bytes.len() {
                    return;
                }
                (bytes[offset..offset + size].to_vec(), None)
            };
            let mut s = seen_p.lock().unwrap();
            s.layouts.insert((kind, mapoffset as u32));
            match kpipewire {
                Some(true) => s.kpipewire_same += 1,
                Some(false) => s.kpipewire_differs += 1,
                None => {}
            }
            let now = Instant::now();
            s.first.get_or_insert(now);
            s.last = Some(now);
            s.frames += 1;
            s.image = frame;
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
        .connect(spa::utils::Direction::Input, node, pw::stream::StreamFlags::AUTOCONNECT, &mut params)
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
    for (kind, mapoffset) in &s.layouts {
        println!("BUFFER {kind} mapoffset {mapoffset}");
    }
    println!("KPIPEWIRE-VIEW same {} differs {}", s.kpipewire_same, s.kpipewire_differs);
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
