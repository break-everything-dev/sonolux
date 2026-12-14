//! The daemon's control protocol.
//!
//! Transport: a Unix stream socket at [`crate::paths::socket_path`], carrying
//! newline-delimited JSON. A client sends [`ClientMessage`]s; the daemon
//! answers each with exactly one [`ServerMessage`] carrying the same `id` and a
//! `response`. After a [`Request::Subscribe`], the daemon also pushes
//! [`ServerMessage`]s with an `event` and no `id`.
//!
//! The protocol is versioned by [`PROTOCOL_VERSION`]; unknown fields are
//! ignored so minor additions stay compatible.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::config::{InstanceConfig, Mode};
use crate::output::OutputInfo;
use crate::preset::{Category, Cost, ParamSpec, ParamValue};

/// Current protocol version.
pub const PROTOCOL_VERSION: u32 = 1;
/// Longest accepted line, in bytes.
pub const MAX_MESSAGE_BYTES: usize = 1 << 20;

/// IPC failures.
#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    /// No daemon is listening.
    #[error("the Sonolux daemon is not running (no socket at {0})")]
    NotRunning(String),
    /// Socket I/O failed.
    #[error("IPC I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// A message could not be encoded or decoded.
    #[error("IPC protocol error: {0}")]
    Protocol(String),
    /// The daemon answered with an error.
    #[error("{message}")]
    Remote {
        /// Error category.
        kind: ErrorKind,
        /// Human-readable message.
        message: String,
    },
    /// The connection closed.
    #[error("the daemon closed the connection")]
    Closed,
}

/// A command for the daemon. `instance: None` means "all running instances".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// Liveness check.
    Ping,
    /// Overall status.
    Status,
    /// All presets with metadata.
    ListPresets,
    /// All palettes.
    ListPalettes,
    /// Running instances.
    ListInstances,
    /// Monitors.
    ListOutputs,
    /// Switch preset.
    SetPreset {
        /// Target instance.
        #[serde(default)]
        instance: Option<String>,
        /// Preset id.
        preset: String,
    },
    /// Next preset in the playlist.
    Next {
        /// Target instance.
        #[serde(default)]
        instance: Option<String>,
    },
    /// Previous preset.
    Previous {
        /// Target instance.
        #[serde(default)]
        instance: Option<String>,
    },
    /// A random preset.
    Random {
        /// Target instance.
        #[serde(default)]
        instance: Option<String>,
    },
    /// Set a parameter of the current preset.
    SetParam {
        /// Target instance.
        #[serde(default)]
        instance: Option<String>,
        /// Parameter id.
        name: String,
        /// New value.
        value: ParamValue,
    },
    /// Override the palette (`"preset"`, `"auto"`, `"accent"` or an id).
    SetPalette {
        /// Target instance.
        #[serde(default)]
        instance: Option<String>,
        /// Palette selector.
        palette: String,
    },
    /// Pause rendering (surfaces stay, frozen or hidden).
    Pause {
        /// Target instance.
        #[serde(default)]
        instance: Option<String>,
    },
    /// Resume rendering.
    Resume {
        /// Target instance.
        #[serde(default)]
        instance: Option<String>,
    },
    /// Toggle pause.
    TogglePause {
        /// Target instance.
        #[serde(default)]
        instance: Option<String>,
    },
    /// Change opacity 0..1.
    SetOpacity {
        /// Target instance.
        #[serde(default)]
        instance: Option<String>,
        /// Opacity.
        opacity: f32,
    },
    /// Start a new instance.
    StartInstance {
        /// Its configuration (name must be unique).
        instance: InstanceConfig,
    },
    /// Stop (close) an instance.
    StopInstance {
        /// Instance name.
        name: String,
    },
    /// Open a full-screen visualizer.
    OpenFullscreen {
        /// Output selector (default: primary).
        #[serde(default)]
        output: Option<String>,
        /// Preset (default: playlist).
        #[serde(default)]
        preset: Option<String>,
    },
    /// Re-read the config file and apply it.
    ReloadConfig,
    /// Re-scan preset directories (picks up edited shaders).
    ReloadPresets,
    /// Receive [`Event`]s on this connection from now on.
    Subscribe {
        /// Also stream audio levels (~15 Hz) for meters.
        #[serde(default)]
        levels: bool,
    },
    /// Shut the daemon down.
    Quit,
}

/// Error categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// Unknown preset, instance, output, parameter...
    NotFound,
    /// Bad value.
    InvalidArgument,
    /// Not possible in this session (e.g. no layer-shell and no XWayland).
    Unsupported,
    /// Something broke inside the daemon.
    Internal,
}

/// Preset metadata for listings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetInfo {
    /// Id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Author.
    pub author: String,
    /// Family.
    pub category: Category,
    /// Tags.
    pub tags: Vec<String>,
    /// Works as a transparent desktop layer.
    pub transparent: bool,
    /// GPU cost hint.
    pub cost: Cost,
    /// Parameters.
    pub params: Vec<ParamSpec>,
    /// `"builtin"` or the directory it was loaded from.
    pub origin: String,
    /// The preset's suggested palette id (`[defaults] palette`), used by the
    /// GUI for placeholder thumbnails. Absent from older daemons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<String>,
}

impl PresetInfo {
    /// Build from a loaded preset.
    pub fn from_preset(p: &crate::preset::Preset) -> Self {
        let m = &p.manifest;
        Self {
            id: m.id.clone(),
            name: m.name.clone(),
            description: m.description.clone(),
            author: m.author.clone(),
            category: m.category,
            tags: m.tags.clone(),
            transparent: m.transparent,
            cost: m.cost,
            params: m.params.clone(),
            origin: match &p.origin {
                crate::preset::PresetOrigin::Builtin => "builtin".into(),
                crate::preset::PresetOrigin::User(path) => path.display().to_string(),
            },
            palette: m.defaults.palette.clone(),
        }
    }
}

/// Palette metadata for listings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaletteInfo {
    /// Id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Eight evenly spaced sample colours (`#rrggbb`) for swatches.
    pub swatch: Vec<String>,
}

/// State of a running instance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstanceStatus {
    /// Name.
    pub name: String,
    /// Mode.
    pub mode: Mode,
    /// Outputs it is shown on.
    pub outputs: Vec<String>,
    /// Current preset id.
    pub preset: String,
    /// Current parameter values.
    pub params: Vec<(String, ParamValue)>,
    /// Palette selector in effect.
    pub palette: String,
    /// Paused by the user.
    pub paused: bool,
    /// Idle because of silence or occlusion.
    pub idle: bool,
    /// Measured frames per second (0 when idle).
    pub fps: f32,
    /// Opacity.
    pub opacity: f32,
}

/// Audio capture state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", content = "detail", rename_all = "snake_case")]
pub enum AudioState {
    /// Capturing and hearing sound.
    Playing,
    /// Capturing, but silent.
    Silent,
    /// Trying to (re)connect to the sound server.
    Connecting,
    /// Capture failed.
    Error(String),
}

/// Daemon status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusInfo {
    /// Daemon version.
    pub version: String,
    /// Process id.
    pub pid: u32,
    /// Seconds since start.
    pub uptime_secs: u64,
    /// Audio backend in use.
    pub audio_backend: String,
    /// Audio device/source in use.
    pub audio_device: String,
    /// Audio state.
    pub audio_state: AudioState,
    /// Platform backend in use (`wayland-layer-shell`, `x11`, `winit-wayland`...).
    pub platform: String,
    /// Detected compositor / window manager.
    pub compositor: String,
    /// Instances.
    pub instances: Vec<InstanceStatus>,
}

/// Reply to a [`Request`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Response {
    /// Done.
    Ok,
    /// Reply to [`Request::Ping`].
    Pong {
        /// Daemon version.
        version: String,
    },
    /// Reply to [`Request::Status`].
    Status(StatusInfo),
    /// Reply to [`Request::ListPresets`].
    Presets(Vec<PresetInfo>),
    /// Reply to [`Request::ListPalettes`].
    Palettes(Vec<PaletteInfo>),
    /// Reply to [`Request::ListInstances`].
    Instances(Vec<InstanceStatus>),
    /// Reply to [`Request::ListOutputs`].
    Outputs(Vec<OutputInfo>),
    /// The request failed.
    Error {
        /// Category.
        kind: ErrorKind,
        /// Message for humans.
        message: String,
    },
}

/// Pushed to subscribed clients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// An instance switched preset.
    PresetChanged {
        /// Instance.
        instance: String,
        /// New preset id.
        preset: String,
    },
    /// An instance started.
    InstanceStarted {
        /// Instance.
        instance: String,
    },
    /// An instance stopped.
    InstanceStopped {
        /// Instance.
        instance: String,
    },
    /// Pause state changed.
    PausedChanged {
        /// Instance.
        instance: String,
        /// New state.
        paused: bool,
    },
    /// Config was reloaded.
    ConfigReloaded,
    /// Audio levels (only with `Subscribe { levels: true }`).
    Levels {
        /// Overall energy 0..1.
        energy: f32,
        /// Bass 0..1.
        bass: f32,
        /// Mids 0..1.
        mid: f32,
        /// Treble 0..1.
        treble: f32,
        /// Beat pulse 0..1.
        beat: f32,
    },
    /// The daemon is exiting.
    ShuttingDown,
}

/// Client → daemon envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientMessage {
    /// Protocol version.
    pub v: u32,
    /// Correlation id, echoed in the response.
    pub id: u64,
    /// The request.
    pub request: Request,
}

/// Daemon → client envelope: either a response (with `id`) or an event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerMessage {
    /// Protocol version.
    pub v: u32,
    /// Correlation id of the request this answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    /// Response payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<Response>,
    /// Event payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<Event>,
}

impl ServerMessage {
    /// A response envelope.
    pub fn response(id: u64, response: Response) -> Self {
        Self { v: PROTOCOL_VERSION, id: Some(id), response: Some(response), event: None }
    }

    /// An event envelope.
    pub fn event(event: Event) -> Self {
        Self { v: PROTOCOL_VERSION, id: None, response: None, event: Some(event) }
    }
}

/// Write one message as a JSON line and flush.
pub fn write_message<W: Write, T: Serialize>(w: &mut W, msg: &T) -> Result<(), IpcError> {
    let mut line = serde_json::to_vec(msg).map_err(|e| IpcError::Protocol(e.to_string()))?;
    line.push(b'\n');
    w.write_all(&line)?;
    w.flush()?;
    Ok(())
}

/// Read one JSON-line message. `Ok(None)` on clean end of stream.
pub fn read_message<R: BufRead, T: DeserializeOwned>(r: &mut R) -> Result<Option<T>, IpcError> {
    let mut line = Vec::new();
    let n = std::io::Read::take(&mut *r, MAX_MESSAGE_BYTES as u64 + 1).read_until(b'\n', &mut line)?;
    if n == 0 {
        return Ok(None);
    }
    if line.len() > MAX_MESSAGE_BYTES {
        return Err(IpcError::Protocol("message too large".into()));
    }
    serde_json::from_slice(&line).map(Some).map_err(|e| IpcError::Protocol(e.to_string()))
}

/// Blocking IPC client, shared by the CLI and the GUI.
#[derive(Debug)]
pub struct Client {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
    next_id: u64,
}

impl Client {
    /// Connect to the daemon at `path` (see [`crate::paths::socket_path`]).
    pub fn connect(path: &Path) -> Result<Self, IpcError> {
        let stream = UnixStream::connect(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => {
                IpcError::NotRunning(path.display().to_string())
            }
            _ => IpcError::Io(e),
        })?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        Ok(Self { reader: BufReader::new(stream.try_clone()?), writer: stream, next_id: 1 })
    }

    /// Connect to the default socket.
    pub fn connect_default() -> Result<Self, IpcError> {
        Self::connect(&crate::paths::socket_path())
    }

    /// Send a request and wait for its response. Events that arrive first
    /// are discarded; use [`Client::next_event`] on a subscribed client.
    /// A [`Response::Error`] is turned into [`IpcError::Remote`].
    pub fn request(&mut self, request: Request) -> Result<Response, IpcError> {
        let id = self.next_id;
        self.next_id += 1;
        write_message(&mut self.writer, &ClientMessage { v: PROTOCOL_VERSION, id, request })?;
        loop {
            let msg: ServerMessage = read_message(&mut self.reader)?.ok_or(IpcError::Closed)?;
            if msg.id == Some(id) {
                return match msg.response {
                    Some(Response::Error { kind, message }) => Err(IpcError::Remote { kind, message }),
                    Some(r) => Ok(r),
                    None => Err(IpcError::Protocol("response without payload".into())),
                };
            }
        }
    }

    /// Block until the next pushed event (after [`Request::Subscribe`]).
    /// `timeout: None` waits forever.
    pub fn next_event(&mut self, timeout: Option<Duration>) -> Result<Event, IpcError> {
        self.writer.set_read_timeout(timeout)?;
        loop {
            let msg: ServerMessage = read_message(&mut self.reader)?.ok_or(IpcError::Closed)?;
            if let Some(event) = msg.event {
                return Ok(event);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_json_shape_is_stable() {
        let msg = ClientMessage {
            v: 1,
            id: 7,
            request: Request::SetPreset { instance: None, preset: "aurora".into() },
        };
        let json = serde_json::to_string(&msg).unwrap();
        assert_eq!(
            json,
            r#"{"v":1,"id":7,"request":{"type":"set_preset","instance":null,"preset":"aurora"}}"#
        );
        let minimal: ClientMessage =
            serde_json::from_str(r#"{"v":1,"id":1,"request":{"type":"next"}}"#).unwrap();
        assert_eq!(minimal.request, Request::Next { instance: None });
    }

    #[test]
    fn framing_round_trips() {
        let mut buf = Vec::new();
        let sent =
            ServerMessage::event(Event::PresetChanged { instance: "desktop".into(), preset: "bars".into() });
        write_message(&mut buf, &sent).unwrap();
        write_message(&mut buf, &ServerMessage::response(3, Response::Ok)).unwrap();
        let mut r = std::io::Cursor::new(buf);
        let a: ServerMessage = read_message(&mut r).unwrap().unwrap();
        let b: ServerMessage = read_message(&mut r).unwrap().unwrap();
        assert_eq!(a, sent);
        assert_eq!(b.response, Some(Response::Ok));
        assert!(read_message::<_, ServerMessage>(&mut r).unwrap().is_none());
    }

    #[test]
    fn preset_info_palette_is_optional() {
        let json = r#"{"id":"a","name":"A","description":"","author":"x","category":"modern","tags":[],
            "transparent":true,"cost":"low","params":[],"origin":"builtin"}"#;
        let info: PresetInfo = serde_json::from_str(json).unwrap();
        assert_eq!(info.palette, None);
        let text = serde_json::to_string(&info).unwrap();
        assert!(!text.contains("palette"));
    }

    #[test]
    fn client_talks_to_a_server() {
        let dir = std::env::temp_dir().join(format!("sonolux-ipc-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.sock");
        let _ = std::fs::remove_file(&path);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            let msg: ClientMessage = read_message(&mut reader).unwrap().unwrap();
            assert_eq!(msg.request, Request::Ping);
            write_message(
                &mut writer,
                &ServerMessage::response(msg.id, Response::Pong { version: "x".into() }),
            )
            .unwrap();
        });
        let mut client = Client::connect(&path).unwrap();
        assert_eq!(client.request(Request::Ping).unwrap(), Response::Pong { version: "x".into() });
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
