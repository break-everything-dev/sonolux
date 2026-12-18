//! `pipewire` backend: native PipeWire capture of the default sink's monitor.
//!
//! The capture thread runs a PipeWire main loop (blocking in `poll`); the
//! stream's `process` callback runs on that same thread and pushes samples
//! into the ring buffer. Without an explicit target the stream asks for the
//! sink monitor (`stream.capture.sink = true`) and leaves routing to the
//! session manager, which also moves it when the default output changes.
//! A core error (server gone) ends the loop and we reconnect with backoff.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use pipewire as pw;
use pw::spa;
use sonolux_core::config::AudioConfig;
use spa::param::format::{MediaSubtype, MediaType};
use spa::param::format_utils;
use spa::pod::Pod;

use super::{lock, Backoff, Sink};
use crate::SourceInfo;

/// Check that a PipeWire server answers.
pub(crate) fn probe() -> Result<String, String> {
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(|e| e.to_string())?;
    let context = pw::context::ContextRc::new(&mainloop, None).map_err(|e| e.to_string())?;
    let _core = context.connect_rc(None).map_err(|e| format!("no PipeWire server: {e}"))?;
    Ok("PipeWire".to_owned())
}

/// Capture until stopped, reconnecting with backoff.
pub(crate) fn run(cfg: &AudioConfig, sink: Sink) {
    let sink = Rc::new(RefCell::new(sink));
    let mut backoff = Backoff::new();
    loop {
        if sink.borrow().stopped() {
            return;
        }
        sink.borrow().set_connecting();
        let connected = Rc::new(Cell::new(false));
        let result = session(cfg, &sink, &connected);
        if sink.borrow().stopped() {
            return;
        }
        if connected.get() {
            backoff.reset();
        }
        sink.borrow().set_error(match result {
            Ok(()) => "PipeWire connection lost".to_owned(),
            Err(e) => e,
        });
        if backoff.wait(&sink.borrow()) {
            return;
        }
    }
}

/// Split a configured device into (target object, capture the sink monitor?).
/// Pulse-style monitor names (`<sink>.monitor`) target the sink's monitor.
fn target(device: Option<&str>) -> (Option<String>, bool) {
    match device {
        None => (None, true),
        Some(d) => match d.strip_suffix(".monitor") {
            Some(sink) => (Some(sink.to_owned()), true),
            None => (Some(d.to_owned()), false),
        },
    }
}

/// One connection: returns when the server goes away or a stop is requested.
fn session(cfg: &AudioConfig, sink: &Rc<RefCell<Sink>>, connected: &Rc<Cell<bool>>) -> Result<(), String> {
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(|e| format!("main loop: {e}"))?;
    let context = pw::context::ContextRc::new(&mainloop, None).map_err(|e| format!("context: {e}"))?;
    let core = context.connect_rc(None).map_err(|e| format!("cannot connect to PipeWire: {e}"))?;

    // Wake-up channel so `Capture::drop` can end `run()` from another thread.
    let (waker, wake_rx) = pw::channel::channel::<()>();
    let ml = mainloop.clone();
    let _wake = wake_rx.attach(mainloop.loop_(), move |()| ml.quit());
    *lock(&sink.borrow().shared().pw_waker) = Some(waker);
    if sink.borrow().stopped() {
        return Ok(());
    }

    let ml = mainloop.clone();
    let _core_listener = core
        .add_listener_local()
        .error(move |id, _seq, res, message| {
            if id == pw::core::PW_ID_CORE {
                tracing::warn!("PipeWire core error {res}: {message}");
                ml.quit();
            }
        })
        .register();

    let (target_object, capture_sink) = target(cfg.device.as_deref());
    let mut props = pw::properties::PropertiesBox::new();
    props.insert(*pw::keys::MEDIA_TYPE, "Audio");
    props.insert(*pw::keys::MEDIA_CATEGORY, "Capture");
    props.insert(*pw::keys::MEDIA_ROLE, "Music");
    props.insert(*pw::keys::APP_NAME, "Sonolux");
    props.insert(*pw::keys::NODE_NAME, "sonolux");
    props.insert(*pw::keys::NODE_DESCRIPTION, "Sonolux visualizer");
    props.insert(*pw::keys::STREAM_CAPTURE_SINK, if capture_sink { "true" } else { "false" });
    // Ask for small buffers: latency_ms at the usual 48 kHz graph rate.
    let quantum = (cfg.latency_ms.clamp(2, 500) * 48).max(64);
    props.insert(*pw::keys::NODE_LATENCY, format!("{quantum}/48000"));
    // Never hold the graph awake or prevent suspend just for us.
    props.insert("node.passive", "true");
    if let Some(t) = &target_object {
        props.insert("target.object", t.as_str());
    }
    let device_label = match &target_object {
        Some(t) if capture_sink => format!("{t} (monitor)"),
        Some(t) => t.clone(),
        None => "default output (monitor)".to_owned(),
    };

    let stream = pw::stream::StreamRc::new(core.clone(), "Sonolux capture", props)
        .map_err(|e| format!("stream: {e}"))?;
    let channels = Rc::new(Cell::new(0usize));
    let sink_d = Rc::clone(sink);

    let (sink_p, ch_p) = (Rc::clone(sink), Rc::clone(&channels));
    let (sink_s, ml_s, conn_s, label) =
        (Rc::clone(sink), mainloop.clone(), Rc::clone(connected), device_label);
    let _listener = stream
        .add_local_listener_with_user_data(())
        .param_changed(move |_, _, id, param| {
            let Some(param) = param else { return };
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let Ok((media_type, media_subtype)) = format_utils::parse_format(param) else { return };
            if media_type != MediaType::Audio || media_subtype != MediaSubtype::Raw {
                return;
            }
            let mut info = spa::param::audio::AudioInfoRaw::new();
            if info.parse(param).is_ok() {
                let ch = info.channels() as usize;
                ch_p.set(ch);
                sink_p.borrow().set_format(info.rate(), ch as u16);
                tracing::info!(rate = info.rate(), channels = ch, "PipeWire capture format");
            }
        })
        .state_changed(move |_, _, old, new| {
            tracing::debug!("PipeWire stream state {old:?} -> {new:?}");
            match new {
                pw::stream::StreamState::Streaming | pw::stream::StreamState::Paused => {
                    conn_s.set(true);
                    let s = sink_s.borrow();
                    s.set_device(label.clone());
                    s.set_running();
                }
                pw::stream::StreamState::Error(e) => {
                    sink_s.borrow().set_error(format!("PipeWire stream error: {e}"));
                    ml_s.quit();
                }
                pw::stream::StreamState::Unconnected => ml_s.quit(),
                pw::stream::StreamState::Connecting => {}
            }
        })
        .process(move |stream, _| {
            let Some(mut buffer) = stream.dequeue_buffer() else { return };
            let ch = channels.get();
            let Some(data) = buffer.datas_mut().first_mut() else { return };
            let (offset, size) = (data.chunk().offset() as usize, data.chunk().size() as usize);
            if let Some(bytes) = data.data() {
                let end = offset.saturating_add(size).min(bytes.len());
                if ch > 0 && offset < end {
                    sink_d.borrow_mut().push_f32le(&bytes[offset..end], ch);
                }
            }
        })
        .register()
        .map_err(|e| format!("stream listener: {e}"))?;

    // Accept the graph's native rate and channel layout; we downmix ourselves.
    let mut audio_info = spa::param::audio::AudioInfoRaw::new();
    audio_info.set_format(spa::param::audio::AudioFormat::F32LE);
    let obj = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: audio_info.into(),
    };
    let values: Vec<u8> = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(obj),
    )
    .map_err(|e| format!("format pod: {e:?}"))?
    .0
    .into_inner();
    let pod = Pod::from_bytes(&values).ok_or("invalid format pod")?;
    let mut params = [pod];
    stream
        .connect(
            spa::utils::Direction::Input,
            None,
            pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
            &mut params,
        )
        .map_err(|e| format!("stream connect: {e}"))?;

    mainloop.run();
    lock(&sink.borrow().shared().pw_waker).take();
    Ok(())
}

/// Sources via the PipeWire registry: sinks (as `<name>.monitor`) and inputs.
pub(crate) fn list_sources() -> Result<Vec<SourceInfo>, String> {
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(|e| e.to_string())?;
    let context = pw::context::ContextRc::new(&mainloop, None).map_err(|e| e.to_string())?;
    let core = context.connect_rc(None).map_err(|e| format!("no PipeWire server: {e}"))?;
    let registry = core.get_registry().map_err(|e| e.to_string())?;
    let found = Rc::new(RefCell::new(Vec::new()));
    let f = Rc::clone(&found);
    let _reg = registry
        .add_listener_local()
        .global(move |global| {
            let Some(props) = global.props else { return };
            let class = props.get("media.class").unwrap_or_default();
            let name = props.get("node.name").unwrap_or_default().to_owned();
            let description = props.get("node.description").unwrap_or(&name).to_owned();
            match class {
                "Audio/Sink" => f.borrow_mut().push(SourceInfo {
                    name: format!("{name}.monitor"),
                    description: format!("Monitor of {description}"),
                    is_monitor: true,
                    is_default: false,
                }),
                "Audio/Source" => f.borrow_mut().push(SourceInfo {
                    name,
                    description,
                    is_monitor: false,
                    is_default: false,
                }),
                _ => {}
            }
        })
        .register();
    // Round trip: the `done` event for our sync arrives after all globals.
    let pending = core.sync(0).map_err(|e| e.to_string())?;
    let ml = mainloop.clone();
    let _core_listener = core
        .add_listener_local()
        .done(move |id, seq| {
            if id == pw::core::PW_ID_CORE && seq == pending {
                ml.quit();
            }
        })
        .register();
    mainloop.run();
    let list = std::mem::take(&mut *found.borrow_mut());
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_map_to_targets() {
        assert_eq!(target(None), (None, true));
        assert_eq!(target(Some("alsa_output.pci.monitor")), (Some("alsa_output.pci".into()), true));
        assert_eq!(target(Some("alsa_input.usb")), (Some("alsa_input.usb".into()), false));
    }
}
