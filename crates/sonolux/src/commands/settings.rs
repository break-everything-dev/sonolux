//! `sonolux config get|set|unset`: read and change one setting of the
//! config file by its key, and the `KEY=VALUE` editing that `sonolux
//! instance` shares with them.
//!
//! A key is the dotted path the manual uses (`render.fps`,
//! `render.post.bloom`, `presets.aurora.speed`). Values are checked the way
//! the file itself is: the changed config must deserialise, know the key and
//! pass [`Config::problems`], or nothing is written. Writing goes through
//! [`ConfigEditor`], so comments and unknown keys survive.

use anyhow::{anyhow, bail, Result};
use serde::{de::DeserializeOwned, Serialize};
use sonolux_core::config::Config;
use sonolux_core::config_edit::ConfigEditor;
use sonolux_core::ipc::{Client, Request, Response};
use sonolux_core::preset::PresetLibrary;
use toml::{Table, Value};

use super::config_cmd::reference_warnings;
use super::control::{connect, request};
use super::{config_path, pretty_path, socket_path};
use crate::cli::GlobalArgs;
use crate::table::printable;

/// Longest value accepted on the command line: far beyond any real one.
const MAX_VALUE: usize = 64 << 10;

/// The readings of `text`, most specific first: a TOML value, for a list
/// also comma-separated items, and plain text.
fn readings(text: &str, current: Option<&Value>) -> Vec<Value> {
    let parse = |t: &str| toml::from_str::<Table>(&format!("v = {t}")).ok().and_then(|mut t| t.remove("v"));
    let mut out = Vec::new();
    let typed = parse(text);
    if matches!(current, Some(Value::Array(_))) && !matches!(typed, Some(Value::Array(_))) {
        let items: Vec<&str> = text.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        // Bare words are strings, numbers are numbers.
        let item = |s: &str| parse(s).unwrap_or_else(|| Value::String(s.to_owned()));
        out.push(Value::Array(items.iter().copied().map(item).collect()));
        out.push(Value::Array(items.iter().map(|s| Value::String((*s).to_owned())).collect()));
    }
    out.extend(typed);
    out.push(Value::String(text.to_owned()));
    out
}

/// Set (or with an empty `text`, remove, which means the default) the key at
/// `path`, and read the result back as a `T`. Fails for a key `T` does not
/// have and a value it cannot take.
pub fn with_key<T: Serialize + DeserializeOwned>(value: &T, path: &[&str], text: &str) -> Result<T> {
    let key = path.join(".");
    if text.len() > MAX_VALUE {
        bail!("{key}: the value is too long");
    }
    let table = Table::try_from(value)?;
    let current = path
        .split_first()
        .and_then(|(first, rest)| rest.iter().try_fold(table.get(*first)?, |v, k| v.as_table()?.get(*k)));
    if current.is_some_and(Value::is_table) {
        bail!("{key} is a group of settings; name one of them, for example {key}.{}", example(current));
    }
    let readings: Vec<Option<Value>> = if text.trim().is_empty() {
        vec![None]
    } else {
        readings(text.trim(), current).into_iter().map(Some).collect()
    };
    let mut first_error = None;
    for reading in readings {
        let mut table = table.clone();
        put(&mut table, path, reading).map_err(|()| anyhow!("there is no setting called {key}"))?;
        let mut unknown = false;
        let result: Result<T, _> = serde_ignored::deserialize(Value::Table(table), |p| {
            // The unknown part may be a table on the way to the key.
            let p = p.to_string();
            unknown |= key.strip_prefix(&p).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
        });
        match result {
            Ok(_) if unknown => bail!("there is no setting called {key}"),
            Ok(new) => return Ok(new),
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    let e = first_error.map(|e| e.to_string()).unwrap_or_default();
    // The first line says what is wrong; the rest repeats where.
    Err(anyhow!("{key} cannot be {:?}: {}", printable(text), e.lines().next().unwrap_or_default().trim()))
}

/// The first key of a group, for the message above.
fn example(group: Option<&Value>) -> &str {
    group.and_then(Value::as_table).and_then(|t| t.keys().next()).map_or("...", String::as_str)
}

/// Put `value` at `path` (removing the key for `None`), creating tables on
/// the way (`presets.<id>`, `render.post`). Fails if a step is not a table.
fn put(table: &mut Table, path: &[&str], value: Option<Value>) -> Result<(), ()> {
    let (last, parents) = path.split_last().ok_or(())?;
    let mut at = table;
    for step in parents {
        at = at.entry(*step).or_insert_with(|| Value::Table(Table::new())).as_table_mut().ok_or(())?;
    }
    match value {
        Some(v) => at.insert((*last).to_owned(), v),
        None => at.remove(*last),
    };
    Ok(())
}

/// Split a dotted key, pointing `instance` to the commands made for it.
fn key_path(key: &str) -> Result<Vec<&str>> {
    let path: Vec<&str> = key.split('.').collect();
    if path.iter().any(|s| s.is_empty()) {
        bail!("{:?} is not a key; keys look like render.fps (see `sonolux config show`)", printable(key));
    }
    if path[0] == "instance" {
        bail!("visualizers have their own commands: see `sonolux instance --help`");
    }
    Ok(path)
}

/// `sonolux config get KEY`: the effective value (the file's, or the default).
pub fn get(global: &GlobalArgs, key: &str) -> Result<()> {
    let path = key_path(key)?;
    let config = Config::load(&config_path(global))?;
    let table = Table::try_from(&config)?;
    let found = path
        .split_first()
        .and_then(|(first, rest)| rest.iter().try_fold(table.get(*first)?, |v, k| v.as_table()?.get(*k)));
    match found {
        Some(v) if global.json => println!("{}", serde_json::to_string_pretty(v)?),
        Some(Value::Table(t)) => print!("{}", toml::to_string_pretty(t)?),
        // Text without quotes, for scripts.
        Some(Value::String(s)) => println!("{}", printable(s)),
        Some(v) => println!("{v}"),
        // An optional key that is not set, or no key at all?
        None => {
            // Any visualization's table may be missing.
            let overrides = path[0] == "presets" && path.len() <= 3;
            if !overrides && !is_known(&config, &path) {
                bail!("there is no setting called {}", printable(key));
            }
            if global.json {
                println!("null");
            } else if !global.quiet {
                eprintln!("{key} is not set");
            }
        }
    }
    Ok(())
}

/// Whether `path` is a key that exists but has no value: some value fits.
fn is_known(config: &Config, path: &[&str]) -> bool {
    ["0", "text", "true"].iter().any(|v| with_key(config, path, v).is_ok())
}

/// `sonolux config set KEY VALUE`, and `config unset KEY` (`value` empty).
pub fn set(global: &GlobalArgs, key: &str, value: &str) -> Result<()> {
    let path = key_path(key)?;
    let mut editor = ConfigEditor::load(&config_path(global)).map_err(|e| anyhow!("{e}"))?;
    let new = with_key(&editor.edited, &path, value)?;
    if value.trim().is_empty() && !is_known(&editor.edited, &path) && new == editor.edited {
        // Nothing was removed: a key that is not there, or not a key?
        let removable = path.first().is_some_and(|p| *p == "presets");
        if !removable {
            bail!("there is no setting called {}", printable(key));
        }
    }
    check(&editor.edited, &new)?;
    editor.edited = new;
    let changed = save(&mut editor)?;
    let note = if changed { reload_running(global)? } else { None };
    if global.json {
        let out = serde_json::json!({ "key": key, "changed": changed, "restart_needed": note.is_some() });
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    if !global.quiet {
        if changed {
            println!("Saved in {}.", pretty_path(editor.path()));
        } else {
            println!("{key} already has that value.");
        }
    }
    if let Some(note) = note {
        println!("{note}");
    }
    Ok(())
}

/// Refuse a change that makes the config invalid, or names a visualization,
/// parameter or palette that does not exist.
pub fn check(old: &Config, new: &Config) -> Result<()> {
    let problems = new.problems();
    if !problems.is_empty() {
        bail!("{}", problems.join("\n"));
    }
    let library = PresetLibrary::load(&[sonolux_core::paths::user_presets_dir()]);
    let before = reference_warnings(old, &library);
    let added: Vec<String> =
        reference_warnings(new, &library).into_iter().filter(|w| !before.contains(w)).collect();
    if !added.is_empty() {
        bail!("{}", added.join("\n"));
    }
    Ok(())
}

/// Write the edit; `false` if the file already says so.
pub fn save(editor: &mut ConfigEditor) -> Result<bool> {
    editor.save().map_err(|e| anyhow!("{e}"))
}

/// Apply the file to a running daemon, if there is one. Returns what to tell
/// the user when a setting waits for a restart.
pub fn reload_running(global: &GlobalArgs) -> Result<Option<String>> {
    if Client::connect(&socket_path(global)).is_err() {
        return Ok(None);
    }
    let mut client = connect(global)?;
    let Response::Reloaded { restart_needed } = request(&mut client, Request::ReloadConfig)? else {
        return Ok(None);
    };
    Ok((!restart_needed.is_empty()).then(|| {
        format!(
            "{} {} effect only after a restart:\n  {}",
            restart_needed.iter().map(|k| printable(k)).collect::<Vec<_>>().join(", "),
            if restart_needed.len() == 1 { "takes" } else { "take" },
            super::service::restart_command(super::service::runs_under_systemd())
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::config::{Anchor, Dimension, GpuMode, InstanceConfig, Layer};
    use sonolux_core::preset::ParamValue;

    fn set(key: &str, value: &str) -> Result<Config> {
        with_key(&Config::default(), &key.split('.').collect::<Vec<_>>(), value)
    }

    #[test]
    fn every_kind_of_setting_can_be_set() {
        assert_eq!(set("render.fps", "30").unwrap().render.fps, 30);
        // Whole numbers are fine where a fraction is expected.
        assert_eq!(set("render.render_scale", "1").unwrap().render.render_scale, 1.0);
        assert_eq!(set("render.gpu", "software").unwrap().render.gpu, GpuMode::Software);
        assert_eq!(set("render.post.bloom", "0.6").unwrap().render.post.bloom, Some(0.6));
        assert!(!set("usage.history", "false").unwrap().usage.history);
        assert!(!set("default_instance", "false").unwrap().default_instance);
        // Text that looks like something else stays text where text belongs.
        assert_eq!(set("audio.device", "true").unwrap().audio.device.as_deref(), Some("true"));
        assert_eq!(set("audio.device", "12").unwrap().audio.device.as_deref(), Some("12"));
        for list in ["aurora, ink", "[\"aurora\", \"ink\"]", "aurora,ink"] {
            assert_eq!(set("playlist.exclude", list).unwrap().playlist.exclude, ["aurora", "ink"], "{list}");
        }
        assert_eq!(set("playlist.exclude", "aurora").unwrap().playlist.exclude, ["aurora"]);
        let cfg = set("presets.bars.bars", "96").unwrap();
        assert_eq!(cfg.presets["bars"]["bars"], ParamValue::Int(96));
    }

    #[test]
    fn an_empty_value_goes_back_to_the_default() {
        let cfg = set("render.fps", "30").unwrap();
        assert_eq!(with_key(&cfg, &["render", "fps"], "").unwrap(), Config::default());
        let cfg = set("render.post.bloom", "0.6").unwrap();
        assert_eq!(with_key(&cfg, &["render", "post", "bloom"], " ").unwrap(), Config::default());
    }

    #[test]
    fn wrong_keys_and_values_are_refused() {
        for key in ["render.fpss", "nope", "render.fps.x", "a.b.c.d", "render.post.glow"] {
            let e = set(key, "1").unwrap_err().to_string();
            assert!(e.contains("no setting called"), "{key}: {e}");
        }
        assert!(set("render", "1").unwrap_err().to_string().contains("group of settings"));
        for (key, value) in [
            ("render.fps", "fast"),
            ("render.fps", "-1"),
            ("render.fps", "1e99"),
            ("render.osd", "maybe"),
            ("render.gpu", "nvidia"),
            ("render.fps", "[[[[[["),
        ] {
            let e = set(key, value).unwrap_err().to_string();
            assert!(e.contains("cannot be"), "{key}={value}: {e}");
        }
        // Range checks are the config's own.
        assert!(check(&Config::default(), &set("render.fps", "0").unwrap()).is_err());
        assert!(check(&Config::default(), &set("render.render_scale", "nan").unwrap()).is_err());
        assert!(check(&Config::default(), &set("playlist.exclude", "no-such-preset").unwrap()).is_err());
        assert!(check(&Config::default(), &set("presets.bars.no_such", "1").unwrap()).is_err());
        assert!(check(&Config::default(), &set("render.palette", "no-such").unwrap()).is_err());
        assert!(check(&Config::default(), &set("render.fps", "30").unwrap()).is_ok());
        assert!(set("audio.device", &"x".repeat(MAX_VALUE + 1)).is_err());
        assert!(key_path("render..fps").is_err() && key_path("").is_err());
        assert!(key_path("instance.desktop.height").unwrap_err().to_string().contains("sonolux instance"));
    }

    #[test]
    fn instances_take_the_same_values() {
        let set = |key: &str, value: &str| with_key(&InstanceConfig::default(), &[key], value);
        assert_eq!(set("height", "40%").unwrap().height, Dimension::Percent(40.0));
        assert_eq!(set("width", "300").unwrap().width, Dimension::Px(300));
        assert_eq!(set("anchor", "top-left").unwrap().anchor, Anchor::TopLeft);
        assert_eq!(set("layer", "desktop").unwrap().layer, Layer::Bottom);
        assert_eq!(set("margin", "0,10,0,-5").unwrap().margin, [0, 10, 0, -5]);
        assert!(set("margin", "10").is_err());
        assert_eq!(set("preset", "bars").unwrap().preset.as_deref(), Some("bars"));
        assert!(set("glow", "1").is_err());
    }
}
