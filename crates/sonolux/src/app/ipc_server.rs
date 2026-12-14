//! The daemon side of the IPC socket.
//!
//! An accept thread hands each connection to its own reader thread, which
//! parses requests and forwards them to the main loop through a
//! [`Dispatcher`] (which waits for the answer). A per-connection writer thread
//! sends responses and, after `subscribe`, pushed events. Nothing here touches
//! GL or the windowing system.

use std::io::{BufReader, ErrorKind as IoErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use sonolux_core::ipc::{read_message, ClientMessage, ErrorKind, IpcError, Request, Response, ServerMessage};

use super::events::{encode, EventBus, Line};

/// Handles one request on behalf of a connection; called on connection
/// threads, so it must forward to the main loop and wait for the reply.
pub type Dispatcher = Arc<dyn Fn(Request) -> Response + Send + Sync>;

/// Queue length per connection (responses + events).
const QUEUE: usize = 256;
/// How long a stuck client may block its writer thread.
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);

/// What is at the socket path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketState {
    /// Nothing there.
    Free,
    /// A socket file nobody listens on (a crashed daemon).
    Stale,
    /// A live daemon.
    Live,
}

/// Look at `path` without changing anything.
pub fn probe(path: &Path) -> SocketState {
    match UnixStream::connect(path) {
        Ok(_) => SocketState::Live,
        Err(e) if e.kind() == IoErrorKind::NotFound => SocketState::Free,
        Err(_) if path.exists() => SocketState::Stale,
        Err(_) => SocketState::Free,
    }
}

/// Create the socket's directory with mode 0700 (and tighten it if it is
/// Sonolux's own runtime directory).
pub fn prepare_socket_dir(path: &Path) -> Result<()> {
    let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) else {
        return Ok(());
    };
    if !dir.exists() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .with_context(|| format!("cannot create socket directory {}", dir.display()))?;
    }
    if dir == sonolux_core::paths::runtime_dir() {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .with_context(|| format!("cannot restrict permissions of {}", dir.display()))?;
    }
    Ok(())
}

/// Bind the daemon socket: refuses if another daemon is live, removes a stale
/// socket file.
pub fn bind(path: &Path) -> Result<UnixListener> {
    match probe(path) {
        SocketState::Live => bail!(AlreadyRunning(path.to_owned())),
        SocketState::Stale => {
            tracing::info!("removing stale socket {}", path.display());
            std::fs::remove_file(path)
                .with_context(|| format!("cannot remove stale socket {}", path.display()))?;
        }
        SocketState::Free => {}
    }
    prepare_socket_dir(path)?;
    let listener =
        UnixListener::bind(path).with_context(|| format!("cannot listen on {}", path.display()))?;
    // The directory is already private; this is belt and braces.
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    Ok(listener)
}

/// Another daemon already owns the socket.
#[derive(Debug, thiserror::Error)]
#[error("Sonolux is already running (socket {})", .0.display())]
pub struct AlreadyRunning(pub PathBuf);

#[derive(Debug)]
struct Connection {
    stream: UnixStream,
    thread: JoinHandle<()>,
}

/// A running IPC server. Dropping it (or calling [`IpcServer::shutdown`])
/// stops accepting, finishes in-flight replies and removes the socket.
pub struct IpcServer {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
    connections: Arc<Mutex<Vec<Connection>>>,
    bus: EventBus,
}

impl std::fmt::Debug for IpcServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IpcServer").field("path", &self.path).finish_non_exhaustive()
    }
}

impl IpcServer {
    /// Start serving `listener` (bound at `path`).
    pub fn start(listener: UnixListener, path: PathBuf, bus: EventBus, dispatch: Dispatcher) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let connections: Arc<Mutex<Vec<Connection>>> = Arc::default();
        let accept = {
            let (stop, connections, bus) = (stop.clone(), connections.clone(), bus.clone());
            std::thread::Builder::new()
                .name("ipc-accept".into())
                .spawn(move || accept_loop(&listener, &stop, &connections, &bus, &dispatch))
                .context("cannot start IPC thread")?
        };
        tracing::info!("listening on {}", path.display());
        Ok(Self { path, stop, accept: Some(accept), connections, bus })
    }

    /// The socket path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stop accepting, let connections flush, remove the socket.
    pub fn shutdown(&mut self) {
        let Some(accept) = self.accept.take() else {
            return;
        };
        self.stop.store(true, Ordering::SeqCst);
        // Wake the blocking accept() with a throwaway connection.
        let _ = UnixStream::connect(&self.path);
        let _ = accept.join();
        // Readers see end-of-stream; writers flush what is queued and exit.
        self.bus.close();
        let conns = std::mem::take(&mut *self.connections.lock().unwrap_or_else(|p| p.into_inner()));
        for c in &conns {
            let _ = c.stream.shutdown(std::net::Shutdown::Read);
        }
        for c in conns {
            let _ = c.thread.join();
        }
        match std::fs::remove_file(&self.path) {
            Ok(()) => tracing::debug!("removed {}", self.path.display()),
            Err(e) if e.kind() == IoErrorKind::NotFound => {}
            Err(e) => tracing::warn!("cannot remove {}: {e}", self.path.display()),
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn accept_loop(
    listener: &UnixListener,
    stop: &AtomicBool,
    connections: &Mutex<Vec<Connection>>,
    bus: &EventBus,
    dispatch: &Dispatcher,
) {
    static NEXT_CONN: AtomicU64 = AtomicU64::new(1);
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let stream = match stream {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("IPC accept failed: {e}");
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
        };
        let id = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
        let Ok(keep) = stream.try_clone() else { continue };
        let (bus, dispatch) = (bus.clone(), dispatch.clone());
        let spawned = std::thread::Builder::new()
            .name(format!("ipc-conn-{id}"))
            .spawn(move || serve_connection(id, stream, &bus, &dispatch));
        match spawned {
            Ok(thread) => {
                let mut conns = connections.lock().unwrap_or_else(|p| p.into_inner());
                conns.retain(|c| !c.thread.is_finished());
                conns.push(Connection { stream: keep, thread });
            }
            Err(e) => tracing::warn!("cannot start IPC connection thread: {e}"),
        }
    }
}

fn writer_loop(mut stream: UnixStream, rx: Receiver<Line>) {
    for line in rx {
        if stream.write_all(&line).is_err() {
            break;
        }
    }
}

/// Serve one client until it disconnects.
fn serve_connection(conn: u64, stream: UnixStream, bus: &EventBus, dispatch: &Dispatcher) {
    tracing::debug!("IPC client {conn} connected");
    let (tx, rx) = sync_channel::<Line>(QUEUE);
    let writer = match stream.try_clone() {
        Ok(w) => {
            let _ = w.set_write_timeout(Some(WRITE_TIMEOUT));
            std::thread::Builder::new().name(format!("ipc-write-{conn}")).spawn(move || writer_loop(w, rx))
        }
        Err(e) => {
            tracing::warn!("IPC client {conn}: {e}");
            return;
        }
    };
    let mut reader = BufReader::new(stream);
    loop {
        let raw: serde_json::Value = match read_message(&mut reader) {
            Ok(Some(v)) => v,
            Ok(None) => break,
            Err(IpcError::Io(e)) => {
                tracing::debug!("IPC client {conn}: {e}");
                break;
            }
            Err(e) => {
                // Not JSON at all: answer once and keep reading.
                let reply = ServerMessage::response(0, error(ErrorKind::InvalidArgument, e.to_string()));
                if tx.send(encode(&reply)).is_err() {
                    break;
                }
                continue;
            }
        };
        let id = raw.get("id").and_then(serde_json::Value::as_u64).unwrap_or(0);
        let response = match serde_json::from_value::<ClientMessage>(raw) {
            Ok(msg) => match msg.request {
                Request::Subscribe { levels } => {
                    bus.subscribe(conn, tx.clone(), levels);
                    Response::Ok
                }
                request => dispatch(request),
            },
            Err(e) => error(ErrorKind::InvalidArgument, format!("unknown or malformed request: {e}")),
        };
        if tx.send(encode(&ServerMessage::response(id, response))).is_err() {
            break;
        }
    }
    bus.unsubscribe(conn);
    drop(tx);
    if let Ok(w) = writer {
        let _ = w.join();
    }
    tracing::debug!("IPC client {conn} disconnected");
}

/// Shorthand for an error response.
pub fn error(kind: ErrorKind, message: impl Into<String>) -> Response {
    Response::Error { kind, message: message.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::ipc::{Client, Event};

    fn temp_socket(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sonolux-srv-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("sub").join("s.sock")
    }

    fn echo_dispatch() -> Dispatcher {
        Arc::new(|req| match req {
            Request::Ping => Response::Pong { version: "test".into() },
            Request::Quit => Response::Ok,
            _ => error(ErrorKind::Unsupported, "nope"),
        })
    }

    #[test]
    fn serves_requests_and_events_then_cleans_up() {
        let path = temp_socket("basic");
        assert_eq!(probe(&path), SocketState::Free);
        let listener = bind(&path).unwrap();
        let mode = std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        let bus = EventBus::new();
        let mut server = IpcServer::start(listener, path.clone(), bus.clone(), echo_dispatch()).unwrap();
        assert_eq!(probe(&path), SocketState::Live);
        assert!(bind(&path).unwrap_err().downcast_ref::<AlreadyRunning>().is_some());

        let mut client = Client::connect(&path).unwrap();
        assert_eq!(client.request(Request::Ping).unwrap(), Response::Pong { version: "test".into() });
        assert!(matches!(
            client.request(Request::Status),
            Err(IpcError::Remote { kind: ErrorKind::Unsupported, .. })
        ));

        let mut sub = Client::connect(&path).unwrap();
        sub.request(Request::Subscribe { levels: false }).unwrap();
        bus.publish(Event::ConfigReloaded);
        assert_eq!(sub.next_event(Some(Duration::from_secs(5))).unwrap(), Event::ConfigReloaded);

        server.shutdown();
        assert!(!path.exists());
        assert_eq!(probe(&path), SocketState::Free);
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn malformed_lines_get_an_error_reply() {
        let path = temp_socket("bad");
        let listener = bind(&path).unwrap();
        let _server = IpcServer::start(listener, path.clone(), EventBus::new(), echo_dispatch()).unwrap();
        let mut stream = UnixStream::connect(&path).unwrap();
        stream
            .write_all(b"this is not json\n{\"v\":1,\"id\":9,\"request\":{\"type\":\"frobnicate\"}}\n")
            .unwrap();
        let mut reader = BufReader::new(stream);
        let a: ServerMessage = read_message(&mut reader).unwrap().unwrap();
        let b: ServerMessage = read_message(&mut reader).unwrap().unwrap();
        assert!(matches!(a.response, Some(Response::Error { kind: ErrorKind::InvalidArgument, .. })));
        assert_eq!(b.id, Some(9));
        assert!(matches!(b.response, Some(Response::Error { kind: ErrorKind::InvalidArgument, .. })));
    }

    #[test]
    fn stale_sockets_are_replaced() {
        let path = temp_socket("stale");
        prepare_socket_dir(&path).unwrap();
        drop(UnixListener::bind(&path).unwrap()); // leaves the file behind
        assert_eq!(probe(&path), SocketState::Stale);
        let listener = bind(&path).unwrap();
        let _server = IpcServer::start(listener, path.clone(), EventBus::new(), echo_dispatch()).unwrap();
        assert_eq!(probe(&path), SocketState::Live);
    }
}
