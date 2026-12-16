//! `sonolux wallpaper`: the KDE Plasma wallpaper and the streams it shows.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, Context, Result};
use sonolux_core::config::{Dimension, InstanceConfig, Mode};
use sonolux_core::ipc::{Request, Response};

use super::control::{background_source, connect, request};
use super::{pretty_path, ExitError, EXIT_NOT_RUNNING};
use crate::cli::{GlobalArgs, WallpaperAction, WallpaperOpenArgs};

/// The Plasma wallpaper package id (its folder name).
pub const PLASMA_PLUGIN_ID: &str = "io.github.break_everything_dev.sonolux";

/// The package's files: (path inside the package, contents). `@SONOLUX_BIN@`
/// is replaced by the path of the installed `sonolux` command.
const PLASMA_FILES: [(&str, &str); 5] = [
    ("metadata.json", include_str!("../../../../data/plasma/wallpaper/metadata.json")),
    ("contents/config/main.xml", include_str!("../../../../data/plasma/wallpaper/contents/config/main.xml")),
    ("contents/ui/main.qml", include_str!("../../../../data/plasma/wallpaper/contents/ui/main.qml")),
    ("contents/ui/Stream.qml", include_str!("../../../../data/plasma/wallpaper/contents/ui/Stream.qml")),
    ("contents/ui/config.qml", include_str!("../../../../data/plasma/wallpaper/contents/ui/config.qml")),
];

/// Run `sonolux wallpaper ...`.
pub fn run(global: &GlobalArgs, action: &WallpaperAction) -> Result<()> {
    match action {
        WallpaperAction::Install => install(global),
        WallpaperAction::Uninstall => uninstall(global),
        WallpaperAction::Open(args) => open(global, args),
        WallpaperAction::Close { name } => {
            let mut client = connect(global)?;
            // Only streams: a visualizer of the same name stays.
            let Response::Instances(all) = request(&mut client, Request::ListInstances)? else {
                return Err(anyhow!("unexpected reply from the daemon"));
            };
            match all.iter().find(|i| i.name == *name) {
                None => return Err(anyhow!("no stream named {name:?}")),
                Some(i) if i.mode != Mode::Stream => {
                    return Err(anyhow!("{name:?} is not a stream (use `sonolux stop` for visualizers)"))
                }
                Some(_) => {}
            }
            request(&mut client, Request::StopInstance { name: name.clone() })?;
            if !global.quiet && !global.json {
                println!("Stopped {name}.");
            }
            Ok(())
        }
    }
}

/// Where Plasma looks for the user's wallpapers.
pub fn plasma_dir() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"));
    data.join("plasma/wallpapers").join(PLASMA_PLUGIN_ID)
}

/// Write the package into `dir`, with `bin` as the sonolux command.
pub fn write_plasma_package(dir: &Path, bin: &str) -> Result<()> {
    for (path, text) in PLASMA_FILES {
        let target = dir.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("cannot create {}", parent.display()))?;
        }
        std::fs::write(&target, text.replace("@SONOLUX_BIN@", bin))
            .with_context(|| format!("cannot write {}", target.display()))?;
    }
    Ok(())
}

/// KPipeWire's QML module, which shows the stream, in the usual places.
pub fn kpipewire_found() -> bool {
    let roots = ["/usr/lib", "/usr/lib64", "/usr/local/lib"];
    let subdirs = ["qt6/qml/org/kde/pipewire", "qml/org/kde/pipewire"];
    roots.iter().any(|root| {
        let multiarch = std::fs::read_dir(root)
            .map(|d| d.filter_map(Result::ok).map(|e| e.path()).collect::<Vec<_>>())
            .unwrap_or_default();
        std::iter::once(PathBuf::from(root))
            .chain(multiarch)
            .any(|base| subdirs.iter().any(|s| base.join(s).is_dir()))
    })
}

fn install(global: &GlobalArgs) -> Result<()> {
    let bin = std::env::current_exe().context("cannot find the sonolux command")?;
    let bin = bin.to_string_lossy();
    if bin.contains('"') || bin.contains('\\') {
        return Err(anyhow!("the sonolux command's path ({bin}) has characters the wallpaper cannot use"));
    }
    let dir = plasma_dir();
    write_plasma_package(&dir, &bin)?;
    if global.quiet {
        return Ok(());
    }
    if global.json {
        println!("{}", serde_json::json!({ "installed": dir, "id": PLASMA_PLUGIN_ID }));
        return Ok(());
    }
    println!("Installed the Sonolux wallpaper for KDE Plasma 6 in {}.", pretty_path(&dir));
    println!("Right-click the desktop, choose \"Desktop and Wallpaper\", and pick \"Sonolux\".");
    if !kpipewire_found() {
        println!(
            "Note: KDE's PipeWire module for QML (kpipewire) was not found; without it the wallpaper\n\
             shows only the picture. Install it from your distribution (it comes with Plasma)."
        );
    }
    Ok(())
}

fn uninstall(global: &GlobalArgs) -> Result<()> {
    let dir = plasma_dir();
    if dir.exists() {
        std::fs::remove_dir_all(&dir).with_context(|| format!("cannot remove {}", dir.display()))?;
        if !global.quiet && !global.json {
            println!("Removed {}. Choose another wallpaper in Plasma's settings.", pretty_path(&dir));
        }
    } else if !global.quiet && !global.json {
        println!("The Sonolux wallpaper is not installed in {}.", pretty_path(&dir));
    }
    Ok(())
}

/// The program that ran us, skipping the shells in between.
fn parent_program() -> Option<u32> {
    const SHELLS: [&str; 7] = ["sh", "bash", "dash", "zsh", "fish", "busybox", "env"];
    // SAFETY: getppid has no preconditions.
    let mut pid = unsafe { libc::getppid() } as u32;
    for _ in 0..8 {
        let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        if !SHELLS.contains(&comm.trim()) {
            return Some(pid);
        }
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // pid (comm) state ppid ...; comm may contain spaces and parentheses.
        let after = &stat[stat.rfind(')')? + 1..];
        pid = after.split_whitespace().nth(1)?.parse().ok()?;
        if pid <= 1 {
            return None;
        }
    }
    None
}

/// Connect to the daemon, starting it when it is not running: the
/// enabled service (with your visualizers, as at login), else a daemon
/// without the configured visualizers.
fn connect_or_start(global: &GlobalArgs) -> Result<sonolux_core::ipc::Client> {
    let not_running =
        |e: &anyhow::Error| e.downcast_ref::<ExitError>().is_some_and(|x| x.code == EXIT_NOT_RUNNING);
    match connect(global) {
        Ok(client) => return Ok(client),
        Err(e) if not_running(&e) => {}
        Err(e) => return Err(e),
    }
    // The default socket only: a custom one belongs to another daemon.
    if global.socket.is_none() && global.config.is_none() && super::service::start_enabled_service() {
        for _ in 0..50 {
            if let Ok(client) = connect(global) {
                return Ok(client);
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    let exe = std::env::current_exe().context("cannot find the sonolux command")?;
    let mut cmd = Command::new(exe);
    if let Some(c) = &global.config {
        cmd.arg("--config").arg(c);
    }
    if let Some(s) = &global.socket {
        cmd.arg("--socket").arg(s);
    }
    if let Some(gpu) = global.gpu {
        cmd.arg("--gpu").arg(gpu.as_str());
    }
    let out = cmd
        .args(["--quiet", "daemon", "--detach", "--no-instances"])
        .stdin(std::process::Stdio::null())
        .output()
        .context("cannot start the Sonolux daemon")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let last = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
        // Somebody else (another screen's wallpaper) started it meanwhile:
        // give it a moment to answer.
        for _ in 0..25 {
            if let Ok(client) = connect(global) {
                return Ok(client);
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        return Err(anyhow!("cannot start the Sonolux daemon: {last}"));
    }
    connect(global)
}

fn open(global: &GlobalArgs, args: &WallpaperOpenArgs) -> Result<()> {
    let background = match args.background.as_deref() {
        None => None,
        Some(s) if ["none", "off", ""].contains(&s.trim().to_ascii_lowercase().as_str()) => None,
        Some(s) => Some(background_source(s)?),
    };
    let owner = match args.owner.as_deref() {
        None => None,
        Some("parent") => parent_program(),
        Some(pid) => {
            Some(pid.parse::<u32>().map_err(|_| anyhow!("--owner: expected a process id or `parent`"))?)
        }
    };
    let mut instance = InstanceConfig {
        name: args.name.clone(),
        mode: Mode::Stream,
        width: Dimension::Px(args.size.0),
        height: Dimension::Px(args.size.1),
        preset: args.preset.clone(),
        background_image: background,
        autostart: false,
        ..InstanceConfig::default()
    };
    if let Some(fit) = args.fit {
        instance.background_fit = fit;
    }
    if let Some(backdrop) = args.backdrop {
        instance.backdrop = backdrop;
    }
    let mut client = connect_or_start(global)?;
    let response = request(
        &mut client,
        Request::OpenStream {
            instance: Box::new(instance),
            palette: args.palette.clone(),
            owner,
            expire: args.expire,
        },
    )?;
    let Response::Stream(info) = response else {
        return Err(anyhow!("unexpected reply from the daemon"));
    };
    if global.json {
        println!("{}", serde_json::to_string(&info)?);
    } else if !global.quiet {
        let serial = info.serial.map(|s| format!(", serial {s}")).unwrap_or_default();
        println!("{}: PipeWire node {}{serial}, {}x{}", info.instance, info.node, info.width, info.height);
    }
    Ok(())
}
