//! Video streams through PipeWire: how a [`Mode::Stream`] instance reaches
//! the program that shows it (the Sonolux wallpaper for KDE Plasma shows
//! one with KPipeWire's `PipeWireSourceItem`).
//!
//! One thread runs a PipeWire main loop with every stream on it. Each stream
//! is a *driver* video source with a fixed size in RGBA (or RGBx): it moves
//! the graph itself, once per frame it gets. The visualizer's main thread
//! renders the frames (it owns the instances and their renderers) when the
//! hub asks for them ([`HubEvent::Tick`], at the frame rate while somebody
//! watches), and sends them back here to be copied into the stream's
//! shared-memory buffers.
//!
//! [`Mode::Stream`]: sonolux_core::config::Mode::Stream
//!
//! The buffers are Sonolux's own, one memfd each (see `buffers`): that is the
//! layout KPipeWire reads correctly.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pipewire as pw;
use pw::spa;
use spa::pod::{Pod, Property, Value};

mod buffers;

/// What the hub tells the visualizer.
#[derive(Debug)]
pub enum HubEvent {
    /// The stream `key` is registered and can be connected to.
    Ready {
        /// Stream key (the instance name).
        key: String,
        /// Node id.
        node: u32,
        /// `object.serial` of the node, when PipeWire gives one.
        serial: Option<u64>,
    },
    /// Somebody started (`true`) or stopped watching stream `key`.
    Streaming {
        /// Stream key.
        key: String,
        /// Frames are wanted.
        on: bool,
    },
    /// Stream `key` is gone (PipeWire removed it, or it could not be made).
    Gone {
        /// Stream key.
        key: String,
        /// Why.
        error: String,
    },
    /// Time to render the next frame of every stream that is watched.
    Tick,
    /// The connection to PipeWire is gone, and every stream with it.
    Lost(String),
}

enum Command {
    Open { key: String, size: (u32, u32), description: String },
    Close(String),
    Resize { key: String, size: (u32, u32) },
    Frame { key: String, data: Vec<u8> },
    Quit,
}

/// Where frames go: (stream key, RGBA bytes).
pub type FrameSink = Box<dyn Fn(&str, Vec<u8>) + Send>;

/// Buffers travel to the PipeWire thread and back.
type Pool = Arc<Mutex<Vec<Vec<u8>>>>;

/// The PipeWire thread and its streams.
pub struct Hub {
    sender: pw::channel::Sender<Command>,
    thread: Option<std::thread::JoinHandle<()>>,
    pool: Pool,
    /// A tick was sent and not handled yet (see [`Hub::tick_done`]).
    ticking: Arc<AtomicBool>,
    /// Ticks are sent every this many frame intervals (see [`Hub::set_divider`]).
    divider: Arc<AtomicU32>,
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub").finish_non_exhaustive()
    }
}

impl Hub {
    /// Connect to PipeWire on a new thread. `report` delivers events to the
    /// visualizer (it returns `false` once nobody listens).
    pub fn spawn(
        interval: Duration,
        report: impl Fn(HubEvent) -> bool + Send + 'static,
    ) -> Result<Self, String> {
        let (sender, receiver) = pw::channel::channel::<Command>();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let pool: Pool = Arc::default();
        let ticking = Arc::new(AtomicBool::new(false));
        let divider = Arc::new(AtomicU32::new(1));
        let shared =
            Shared { pool: Arc::clone(&pool), ticking: Arc::clone(&ticking), divider: Arc::clone(&divider) };
        let thread = std::thread::Builder::new()
            .name("sonolux-stream".into())
            .spawn(move || {
                let report: Rc<dyn Fn(HubEvent) -> bool> = Rc::new(report);
                let result = run(receiver, interval, &report, &shared, &started_tx);
                if let Err(e) = result {
                    // Before `started`: the caller gets the error instead.
                    if started_tx.send(Err(e.clone())).is_err() {
                        report(HubEvent::Lost(e));
                    }
                }
            })
            .map_err(|e| format!("cannot start the stream thread: {e}"))?;
        match started_rx.recv() {
            Ok(Ok(())) => Ok(Self { sender, thread: Some(thread), pool, ticking, divider }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err("the stream thread ended".into())
            }
        }
    }

    /// Create stream `key` of `size` pixels; [`HubEvent::Ready`] follows.
    pub fn open(&self, key: &str, size: (u32, u32), description: &str) {
        let _ = self.sender.send(Command::Open {
            key: key.to_owned(),
            size,
            description: description.to_owned(),
        });
    }

    /// Remove stream `key`.
    pub fn close(&self, key: &str) {
        let _ = self.sender.send(Command::Close(key.to_owned()));
    }

    /// Give stream `key` a new size: the same node and serial, the viewer
    /// renegotiates.
    pub fn resize(&self, key: &str, size: (u32, u32)) {
        let _ = self.sender.send(Command::Resize { key: key.to_owned(), size });
    }

    /// Where another thread sends frames (RGBA, top row first, of the
    /// stream's size), for example the stream render thread.
    pub fn frame_sink(&self) -> FrameSink {
        let sender = self.sender.clone();
        Box::new(move |key, data| {
            let _ = sender.send(Command::Frame { key: key.to_owned(), data });
        })
    }

    /// Tick every `n`th frame interval only (1: every frame), for when
    /// nothing moves and the visualizer only needs to notice sound again.
    pub fn set_divider(&self, n: u32) {
        self.divider.store(n.max(1), Ordering::Relaxed);
    }

    /// A buffer of `len` bytes to render a frame into (recycled).
    pub fn buffer(&self, len: usize) -> Vec<u8> {
        let mut data = self.pool.lock().ok().and_then(|mut p| p.pop()).unwrap_or_default();
        data.resize(len, 0);
        data
    }

    /// The visualizer handled a [`HubEvent::Tick`]; the next one may come.
    pub fn tick_done(&self) {
        self.ticking.store(false, Ordering::Release);
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        let _ = self.sender.send(Command::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// What the PipeWire thread shares with the [`Hub`].
struct Shared {
    pool: Pool,
    ticking: Arc<AtomicBool>,
    divider: Arc<AtomicU32>,
}

/// One stream on the PipeWire thread. Its state is behind a mutex: the
/// stream's callbacks may run on PipeWire's data thread.
struct Entry {
    // Fields drop in order: the listener must go before the stream it is
    // hooked into (destroying the stream frees the hook list).
    _listener: pw::stream::StreamListener<()>,
    stream: pw::stream::StreamRc,
    state: Arc<Mutex<EntryState>>,
}

/// Lock, even if a panic elsewhere poisoned the mutex.
fn lock(state: &Mutex<EntryState>) -> std::sync::MutexGuard<'_, EntryState> {
    state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct EntryState {
    size: (u32, u32),
    /// The frame waiting for the next process callback.
    pending: Option<Vec<u8>>,
    streaming: bool,
    announced: bool,
}

fn run(
    receiver: pw::channel::Receiver<Command>,
    interval: Duration,
    report: &Rc<dyn Fn(HubEvent) -> bool>,
    shared: &Shared,
    started: &std::sync::mpsc::Sender<Result<(), String>>,
) -> Result<(), String> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(|e| format!("PipeWire main loop: {e}"))?;
    let context =
        pw::context::ContextRc::new(&mainloop, None).map_err(|e| format!("PipeWire context: {e}"))?;
    let core = context.connect_rc(None).map_err(|e| format!("cannot connect to PipeWire: {e}"))?;
    let lost = Rc::new(RefCell::new(None::<String>));
    let (ml, lost_c) = (mainloop.clone(), Rc::clone(&lost));
    let _core_listener = core
        .add_listener_local()
        .error(move |id, _seq, res, message| {
            if id == pw::core::PW_ID_CORE {
                *lost_c.borrow_mut() = Some(format!("PipeWire error {res}: {message}"));
                ml.quit();
            }
        })
        .register();

    let entries: Rc<RefCell<HashMap<String, Entry>>> = Rc::default();
    // Ask for frames while somebody watches.
    let (entries_t, report_t) = (Rc::clone(&entries), Rc::clone(report));
    let (ticking_t, divider_t) = (Arc::clone(&shared.ticking), Arc::clone(&shared.divider));
    let count = std::cell::Cell::new(0u32);
    let per_second = (1.0 / interval.as_secs_f64().max(0.002)).round().max(1.0) as u32;
    let timer = mainloop.loop_().add_timer(move |_| {
        count.set(count.get().wrapping_add(1));
        let entries = entries_t.borrow();
        let watched = entries.values().any(|e| lock(&e.state).streaming);
        // Unwatched streams still tick once a second (the visualizer checks
        // on their owners then).
        let every = if watched { divider_t.load(Ordering::Relaxed).max(1) } else { per_second };
        if entries.is_empty() || !count.get().is_multiple_of(every) {
            return;
        }
        drop(entries);
        if !ticking_t.swap(true, Ordering::AcqRel) && !report_t(HubEvent::Tick) {
            ticking_t.store(false, Ordering::Release);
        }
    });
    let interval = interval.max(Duration::from_millis(2));
    let _ = timer.update_timer(Some(interval), Some(interval));

    let ml = mainloop.clone();
    let (entries_c, report_c, pool_c) = (Rc::clone(&entries), Rc::clone(report), Arc::clone(&shared.pool));
    let _receiver = receiver.attach(mainloop.loop_(), move |command| match command {
        Command::Open { key, size, description } => {
            entries_c.borrow_mut().remove(&key);
            match open_stream(&core, &key, size, &description, &report_c, &pool_c) {
                Ok(entry) => {
                    entries_c.borrow_mut().insert(key, entry);
                }
                Err(error) => {
                    report_c(HubEvent::Gone { key, error });
                }
            }
        }
        Command::Resize { key, size } => {
            let entries = entries_c.borrow();
            let Some(entry) = entries.get(&key) else { return };
            lock(&entry.state).size = size;
            // New formats: the link renegotiates, and param_changed sizes the buffers.
            match format_pod(size) {
                Ok(bytes) => {
                    if let Some(pod) = Pod::from_bytes(&bytes) {
                        if let Err(e) = entry.stream.update_params(&mut [pod]) {
                            tracing::warn!("stream {key:?}: cannot change the size: {e}");
                        }
                    }
                }
                Err(e) => tracing::warn!("{e}"),
            }
        }
        Command::Close(key) => {
            if let Some(entry) = entries_c.borrow_mut().remove(&key) {
                let _ = entry.stream.disconnect();
            }
        }
        Command::Frame { key, data } => {
            let entries = entries_c.borrow();
            let Some(entry) = entries.get(&key) else {
                recycle(&pool_c, data);
                return;
            };
            let old = lock(&entry.state).pending.replace(data);
            if let Some(old) = old {
                recycle(&pool_c, old);
            }
            // Run a graph cycle: our process callback queues the frame.
            if let Err(e) = entry.stream.trigger_process() {
                tracing::debug!("stream {key:?}: {e}");
            }
        }
        Command::Quit => ml.quit(),
    });
    let _ = started.send(Ok(()));
    mainloop.run();
    for (_, entry) in entries.borrow_mut().drain() {
        let _ = entry.stream.disconnect();
    }
    if let Some(e) = lost.borrow_mut().take() {
        report(HubEvent::Lost(e));
    }
    Ok(())
}

fn recycle(pool: &Pool, data: Vec<u8>) {
    if let Ok(mut p) = pool.lock() {
        if p.len() < 8 {
            p.push(data);
        }
    }
}

fn serialize(object: spa::pod::Object) -> Result<Vec<u8>, String> {
    spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &Value::Object(object))
        .map(|(cursor, _)| cursor.into_inner())
        .map_err(|e| format!("cannot describe the stream format: {e:?}"))
}

/// The formats offered: RGBA or RGBx (the same bytes; alpha is opaque),
/// exactly `size`, up to 240 frames per second.
fn format_pod(size: (u32, u32)) -> Result<Vec<u8>, String> {
    use spa::param::format::{FormatProperties, MediaSubtype, MediaType};
    use spa::param::video::VideoFormat;
    use spa::utils::{Fraction, Rectangle};
    let object = spa::pod::object!(
        spa::utils::SpaTypes::ObjectParamFormat,
        spa::param::ParamType::EnumFormat,
        spa::pod::property!(FormatProperties::MediaType, Id, MediaType::Video),
        spa::pod::property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        spa::pod::property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::RGBA,
            VideoFormat::RGBA,
            VideoFormat::RGBx
        ),
        spa::pod::property!(
            FormatProperties::VideoSize,
            Rectangle,
            Rectangle { width: size.0, height: size.1 }
        ),
        spa::pod::property!(FormatProperties::VideoFramerate, Fraction, Fraction { num: 0, denom: 1 }),
        spa::pod::property!(
            FormatProperties::VideoMaxFramerate,
            Choice,
            Range,
            Fraction,
            Fraction { num: 30, denom: 1 },
            Fraction { num: 1, denom: 1 },
            Fraction { num: 240, denom: 1 }
        ),
    );
    serialize(object)
}

/// Shared-memory buffers holding one frame each.
fn buffers_pod(size: (u32, u32)) -> Result<Vec<u8>, String> {
    use spa::sys;
    use spa::utils::{Choice, ChoiceEnum, ChoiceFlags};
    let stride = size.0 as i32 * 4;
    let int = |v: i32| Value::Int(v);
    let object = spa::pod::Object {
        type_: sys::SPA_TYPE_OBJECT_ParamBuffers,
        id: sys::SPA_PARAM_Buffers,
        properties: vec![
            Property::new(
                sys::SPA_PARAM_BUFFERS_buffers,
                Value::Choice(spa::pod::ChoiceValue::Int(Choice(
                    ChoiceFlags::empty(),
                    ChoiceEnum::Range { default: 4, min: 2, max: 16 },
                ))),
            ),
            Property::new(sys::SPA_PARAM_BUFFERS_blocks, int(1)),
            Property::new(sys::SPA_PARAM_BUFFERS_size, int(stride * size.1 as i32)),
            Property::new(sys::SPA_PARAM_BUFFERS_stride, int(stride)),
            Property::new(sys::SPA_PARAM_BUFFERS_align, int(16)),
            Property::new(
                sys::SPA_PARAM_BUFFERS_dataType,
                Value::Choice(spa::pod::ChoiceValue::Int(Choice(
                    ChoiceFlags::empty(),
                    // MemFd only (see `buffers`), which we allocate ourselves.
                    ChoiceEnum::Flags {
                        default: 1 << sys::SPA_DATA_MemFd,
                        flags: vec![1 << sys::SPA_DATA_MemFd],
                    },
                ))),
            ),
        ],
    };
    serialize(object)
}

fn open_stream(
    core: &pw::core::CoreRc,
    key: &str,
    size: (u32, u32),
    description: &str,
    report: &Rc<dyn Fn(HubEvent) -> bool>,
    pool: &Pool,
) -> Result<Entry, String> {
    let mut props = pw::properties::PropertiesBox::new();
    props.insert(*pw::keys::MEDIA_TYPE, "Video");
    props.insert(*pw::keys::MEDIA_CATEGORY, "Source");
    props.insert(*pw::keys::MEDIA_ROLE, "Production");
    // Like screen casts: what WirePlumber links video consumers to.
    props.insert(*pw::keys::MEDIA_CLASS, "Video/Source");
    props.insert(*pw::keys::APP_NAME, "Sonolux");
    props.insert(*pw::keys::NODE_NAME, format!("sonolux.{key}"));
    props.insert(*pw::keys::NODE_DESCRIPTION, description);
    let stream = pw::stream::StreamRc::new(core.clone(), &format!("Sonolux {key}"), props)
        .map_err(|e| format!("cannot create the stream: {e}"))?;
    let state = Arc::new(Mutex::new(EntryState { size, pending: None, streaming: false, announced: false }));

    let (state_s, report_s, key_s) = (Arc::clone(&state), Rc::clone(report), key.to_owned());
    let (state_p, key_p, pool_p) = (Arc::clone(&state), key.to_owned(), Arc::clone(pool));
    let state_f = Arc::clone(&state);
    let (state_a, key_a) = (Arc::clone(&state), key.to_owned());
    let listener = stream
        .add_local_listener_with_user_data(())
        .state_changed(move |stream, _, old, new| {
            tracing::debug!("stream {key_s:?}: {old:?} -> {new:?}");
            let mut st = lock(&state_s);
            match new {
                pw::stream::StreamState::Paused | pw::stream::StreamState::Streaming => {
                    if !st.announced && stream.node_id() != pw::constants::ID_ANY {
                        st.announced = true;
                        let serial = stream.properties().get("object.serial").and_then(|s| s.parse().ok());
                        report_s(HubEvent::Ready { key: key_s.clone(), node: stream.node_id(), serial });
                    }
                    let on = matches!(new, pw::stream::StreamState::Streaming);
                    if on != st.streaming {
                        st.streaming = on;
                        report_s(HubEvent::Streaming { key: key_s.clone(), on });
                    }
                }
                // A consumer that cannot take our formats (for example)
                // makes the link fail, not the stream: keep it.
                pw::stream::StreamState::Error(e) => {
                    tracing::warn!("stream {key_s:?}: {e}");
                }
                pw::stream::StreamState::Unconnected | pw::stream::StreamState::Connecting => {
                    if st.streaming {
                        st.streaming = false;
                        report_s(HubEvent::Streaming { key: key_s.clone(), on: false });
                    }
                    // Our own close drops the listener first, so this is
                    // PipeWire removing the node.
                    if st.announced && matches!(new, pw::stream::StreamState::Unconnected) {
                        st.announced = false;
                        report_s(HubEvent::Gone { key: key_s.clone(), error: "PipeWire removed it".into() });
                    }
                }
            }
        })
        .param_changed(move |stream, _, id, param| {
            let Some(param) = param else { return };
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let mut info = spa::param::video::VideoInfoRaw::new();
            if info.parse(param).is_err() {
                return;
            }
            let size = lock(&state_f).size;
            tracing::debug!(
                "stream format {:?} {}x{} (ours {}x{})",
                info.format(),
                info.size().width,
                info.size().height,
                size.0,
                size.1
            );
            match buffers_pod(size) {
                Ok(bytes) => {
                    if let Some(pod) = Pod::from_bytes(&bytes) {
                        if let Err(e) = stream.update_params(&mut [pod]) {
                            tracing::warn!("stream buffers: {e}");
                        }
                    }
                }
                Err(e) => tracing::warn!("{e}"),
            }
        })
        .add_buffer(move |_, _, buffer| {
            let (w, h) = lock(&state_a).size;
            let bytes = w as usize * h as usize * 4;
            if let Err(e) = buffers::allocate(buffer, bytes) {
                tracing::warn!("stream {key_a:?}: {e}");
            }
        })
        .remove_buffer(|_, _, buffer| buffers::free(buffer))
        .process(move |stream, _| {
            let (frame, size) = {
                let mut st = lock(&state_p);
                (st.pending.take(), st.size)
            };
            let Some(frame) = frame else { return };
            let Some(mut buffer) = stream.dequeue_buffer() else {
                tracing::trace!("stream {key_p:?}: no free buffer, frame dropped");
                recycle(&pool_p, frame);
                return;
            };
            let stride = size.0 as usize * 4;
            let datas = buffer.datas_mut();
            let Some(data) = datas.first_mut() else { return };
            let written = match data.data() {
                Some(dst) => {
                    let n = dst.len().min(frame.len());
                    dst[..n].copy_from_slice(&frame[..n]);
                    n
                }
                None => 0,
            };
            let chunk = data.chunk_mut();
            *chunk.offset_mut() = 0;
            *chunk.size_mut() = written as u32;
            *chunk.stride_mut() = stride as i32;
            // The buffer goes to the consumer when `buffer` is dropped.
            recycle(&pool_p, frame);
        })
        .register()
        .map_err(|e| format!("cannot listen to the stream: {e}"))?;

    let format = format_pod(size)?;
    let format = Pod::from_bytes(&format).ok_or("bad stream format")?;
    stream
        .connect(
            spa::utils::Direction::Output,
            None,
            pw::stream::StreamFlags::DRIVER | pw::stream::StreamFlags::ALLOC_BUFFERS,
            &mut [format],
        )
        .map_err(|e| format!("cannot connect the stream: {e}"))?;
    Ok(Entry { stream, _listener: listener, state })
}
