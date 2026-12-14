//! End-to-end with real surfaces: `sonolux run --mode window` on a private
//! Xvfb display (software GL), controlled over IPC. Skipped when Xvfb is not
//! installed.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the right failure

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sonolux_core::ipc::{Client, Request, Response, StatusInfo};

const BIN: &str = env!("CARGO_BIN_EXE_sonolux");

/// Kills the process when dropped.
struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn has_xvfb() -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("Xvfb").is_file()))
}

fn status(socket: &Path) -> Option<StatusInfo> {
    match Client::connect(socket).ok()?.request(Request::Status).ok()? {
        Response::Status(st) => Some(st),
        _ => None,
    }
}

fn wait_until<T>(what: &str, secs: u64, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn window_renders_and_obeys_ipc() {
    if !has_xvfb() {
        eprintln!("Xvfb not installed: skipping");
        return;
    }
    let root: PathBuf = std::env::temp_dir().join(format!("sonolux-xvfb-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("config")).unwrap();
    std::fs::write(root.join("config/config.toml"), "[audio]\nbackend = \"synthetic\"\n[render]\nfps = 30\n")
        .unwrap();
    // A display number unlikely to clash with other test runs.
    let display = format!(":{}", 200 + std::process::id() % 500);
    let _xvfb = Proc(
        Command::new("Xvfb")
            .args([display.as_str(), "-screen", "0", "800x600x24", "-nolisten", "tcp"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let x_socket = PathBuf::from(format!("/tmp/.X11-unix/X{}", &display[1..]));
    wait_until("Xvfb", 20, || x_socket.exists().then_some(()));

    let socket = root.join("sonolux.sock");
    let log = std::fs::File::create(root.join("run.log")).unwrap();
    let mut run = Proc(
        Command::new(BIN)
            .args(["run", "--mode", "window", "--size", "320x180", "--preset", "bars"])
            .env("DISPLAY", &display)
            .env_remove("WAYLAND_DISPLAY")
            .env("SONOLUX_SOCKET", &socket)
            .env("SONOLUX_CONFIG", root.join("config/config.toml"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_CACHE_HOME", root.join("cache"))
            .env("RUST_LOG", "sonolux=debug")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap(),
    );

    // It draws frames (fps > 0) with the requested preset.
    let st = wait_until("frames", 60, || {
        status(&socket).filter(|s| s.instances.first().is_some_and(|i| i.fps > 0.0))
    });
    assert_eq!(st.instances[0].name, "window");
    assert_eq!(st.instances[0].preset, "bars");
    assert_eq!(st.audio_backend, "synthetic");
    assert_ne!(st.platform, "headless");

    // IPC changes what the window shows.
    let mut client = Client::connect(&socket).unwrap();
    client.request(Request::SetPreset { instance: None, preset: "wave".into() }).unwrap();
    wait_until("preset switch", 20, || status(&socket).filter(|s| s.instances[0].preset == "wave"));

    // Quit: the process exits and removes its socket.
    client.request(Request::Quit).unwrap();
    let code = wait_until("exit", 20, || run.0.try_wait().unwrap());
    assert!(code.success(), "{}", std::fs::read_to_string(root.join("run.log")).unwrap_or_default());
    assert!(!socket.exists());
    let _ = std::fs::remove_dir_all(&root);
}
