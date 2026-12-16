//! `sonolux gui`, `sonolux completions`, `sonolux man`.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, Context, Result};
use clap::CommandFactory;

use crate::cli::{Cli, GlobalArgs};

/// Replace this process with `sonolux-gui` (looked up next to this binary first).
/// `--gpu` is passed on as `SONOLUX_GPU`, which the control panel honours.
pub fn gui(global: &GlobalArgs, args: &[String]) -> Result<()> {
    let sibling = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("sonolux-gui")));
    let program = sibling
        .filter(|p| p.is_file())
        .or_else(|| super::find_in_path("sonolux-gui"))
        .ok_or_else(|| anyhow!("sonolux-gui is not installed (it is built from the sonolux-gui crate)"))?;
    let mut cmd = Command::new(&program);
    if let Some(gpu) = global.gpu {
        cmd.env("SONOLUX_GPU", gpu.as_str());
    }
    let err = cmd.args(args).exec();
    Err(anyhow!(err).context(format!("cannot start {}", program.display())))
}

/// Print a completion script for `shell` to stdout.
pub fn completions(shell: clap_complete::Shell) {
    clap_complete::generate(shell, &mut Cli::command(), "sonolux", &mut std::io::stdout());
}

/// Write `sonolux.1` and one page per subcommand (`sonolux-run.1`...) into `dir`.
pub fn man(dir: &Path) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let cmd = Cli::command();
    let mut written = Vec::new();
    write_page(&cmd, "sonolux", dir, &mut written)?;
    for sub in cmd.get_subcommands().filter(|s| !s.is_hide_set()) {
        let name = format!("sonolux-{}", sub.get_name());
        let sub = sub.clone().name(name.clone()).version(cmd.get_version().unwrap_or_default().to_owned());
        write_page(&sub, &name, dir, &mut written)?;
        for nested in sub.get_subcommands() {
            let nested_name = format!("{name}-{}", nested.get_name());
            let nested = nested.clone().name(nested_name.clone());
            write_page(&nested, &nested_name, dir, &mut written)?;
        }
    }
    Ok(written)
}

fn write_page(cmd: &clap::Command, name: &str, dir: &Path, written: &mut Vec<PathBuf>) -> Result<()> {
    let mut buf = Vec::new();
    clap_mangen::Man::new(cmd.clone())
        .render(&mut buf)
        .with_context(|| format!("cannot render {name}(1)"))?;
    let path = dir.join(format!("{name}.1"));
    std::fs::write(&path, buf).with_context(|| format!("cannot write {}", path.display()))?;
    written.push(path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn man_pages_are_written() {
        let dir = std::env::temp_dir().join(format!("sonolux-man-{}", std::process::id()));
        let pages = man(&dir).unwrap();
        assert!(pages.iter().any(|p| p.ends_with("sonolux.1")));
        assert!(pages.iter().any(|p| p.ends_with("sonolux-render.1")));
        assert!(pages.iter().any(|p| p.ends_with("sonolux-config-check.1")));
        let main = std::fs::read_to_string(dir.join("sonolux.1")).unwrap();
        assert!(main.contains("sound made light"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn completions_generate() {
        let mut out = Vec::new();
        clap_complete::generate(clap_complete::Shell::Bash, &mut Cli::command(), "sonolux", &mut out);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("fullscreen") && text.contains("subscribe"));
    }
}
