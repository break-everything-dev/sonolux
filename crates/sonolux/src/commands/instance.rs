//! `sonolux instance list|add|edit|remove`: the saved visualizers
//! (`[[instance]]` tables of the config file), and the running ones they
//! describe. The same as the control panel's Instances page.

use anyhow::{anyhow, bail, Context, Result};
use sonolux_core::config::{Anchor, InstanceConfig, Mode};
use sonolux_core::config_edit::ConfigEditor;
use sonolux_core::ipc::{Client, InstanceStatus, Request, Response};

use super::control::{connect, free_anchor, request};
use super::settings::{check, reload_running, save, with_key};
use super::{config_path, pretty_path, socket_path};
use crate::cli::{GlobalArgs, InstanceAction};
use crate::table::{printable, Table};

/// Run `sonolux instance`.
pub fn run(global: &GlobalArgs, action: &InstanceAction) -> Result<()> {
    match action {
        InstanceAction::List => list(global),
        InstanceAction::Add { name, settings, no_start } => add(global, name, settings, *no_start),
        InstanceAction::Edit { name, settings } => edit(global, name, settings),
        InstanceAction::Remove { name } => remove(global, name),
    }
}

/// Apply `KEY=VALUE` settings to an instance.
fn apply(cfg: &InstanceConfig, settings: &[(String, String)]) -> Result<InstanceConfig> {
    settings.iter().try_fold(cfg.clone(), |cfg, (key, value)| match key.as_str() {
        "name" => bail!("an instance cannot be renamed; add one with the new name and remove the old one"),
        key => with_key(&cfg, &[key], value),
    })
}

/// The running instances, or `None` without a daemon.
fn running(global: &GlobalArgs) -> Result<Option<(Client, Vec<InstanceStatus>)>> {
    if Client::connect(&socket_path(global)).is_err() {
        return Ok(None);
    }
    let mut client = connect(global)?;
    match request(&mut client, Request::ListInstances)? {
        Response::Instances(all) => Ok(Some((client, all))),
        _ => Err(anyhow!("unexpected reply from the daemon")),
    }
}

fn load(global: &GlobalArgs) -> Result<ConfigEditor> {
    ConfigEditor::load(&config_path(global)).map_err(|e| anyhow!("{e}"))
}

fn say(global: &GlobalArgs, text: &str) {
    if !global.quiet && !global.json {
        println!("{text}");
    }
}

fn done(global: &GlobalArgs, cfg: &InstanceConfig) -> Result<()> {
    if global.json {
        println!("{}", serde_json::to_string_pretty(cfg)?);
    }
    Ok(())
}

fn list(global: &GlobalArgs) -> Result<()> {
    let editor = load(global)?;
    let saved = editor.edited.effective_instances();
    let live = running(global)?.map(|(_, all)| all).unwrap_or_default();
    if global.json {
        let mut out: Vec<_> = saved
            .iter()
            .map(|c| {
                let on = live.iter().any(|i| i.name == c.name);
                serde_json::json!({ "name": c.name, "saved": true, "running": on, "config": c })
            })
            .collect();
        for i in live.iter().filter(|i| !saved.iter().any(|c| c.name == i.name)) {
            out.push(serde_json::json!({
                "name": i.name, "saved": false, "running": true, "config": i.config,
            }));
        }
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    if saved.is_empty() && live.is_empty() {
        println!("There is no instance. `sonolux instance add NAME` makes one.");
        return Ok(());
    }
    let place = |c: &InstanceConfig| match c.mode {
        Mode::Desktop => {
            // The word the config file uses.
            let anchor = toml::Value::try_from(c.anchor).ok();
            let anchor = anchor.as_ref().and_then(toml::Value::as_str).unwrap_or_default();
            // Edges stretch along their side, whatever the other size says.
            let size = match c.anchor {
                Anchor::Fill => String::new(),
                Anchor::Top | Anchor::Bottom => format!(" {} high", c.height),
                Anchor::Left | Anchor::Right => format!(" {} wide", c.width),
                _ => format!(" {} x {}", c.width, c.height),
            };
            format!("{anchor}{size}, {}", c.layer.describe())
        }
        _ => String::new(),
    };
    let mode = |m: Mode| format!("{m:?}").to_lowercase();
    let mut t = Table::new(["NAME", "MODE", "MONITOR", "PLACE", "STARTS", "RUNNING"]);
    for c in &saved {
        let on = live.iter().any(|i| i.name == c.name);
        t.row(vec![
            printable(&c.name),
            mode(c.mode),
            printable(&c.output),
            place(c),
            if c.autostart { "with Sonolux" } else { "by hand" }.into(),
            if on { "yes" } else { "no" }.into(),
        ]);
    }
    for i in live.iter().filter(|i| !saved.iter().any(|c| c.name == i.name)) {
        t.row(vec![
            printable(&i.name),
            mode(i.mode),
            printable(&i.outputs.join(", ")),
            i.config.as_deref().map(place).unwrap_or_default(),
            "not saved".into(),
            "yes".into(),
        ]);
    }
    print!("{}", t.render());
    Ok(())
}

fn add(global: &GlobalArgs, name: &str, settings: &[(String, String)], no_start: bool) -> Result<()> {
    let mut editor = load(global)?;
    if editor.instance(name).is_some() {
        bail!("there is an instance called {name:?} already; change it with `sonolux instance edit {name}`");
    }
    let has = |key: &str| settings.iter().any(|(k, _)| k == key);
    let mut cfg = apply(&InstanceConfig { name: name.to_owned(), ..InstanceConfig::default() }, settings)?;
    if cfg.mode == Mode::Desktop {
        if !has("anchor") {
            // Not exactly on top of another one.
            cfg.anchor = free_anchor(global, &editor.edited);
        }
    } else if !has("output") {
        // "all" makes sense for desktop bars, not for one window.
        cfg.output = "primary".into();
    }
    let old = editor.edited.clone();
    editor.add_instance(cfg.clone());
    check(&old, &editor.edited)?;
    save(&mut editor)?;
    let mut started = false;
    if let (false, Some((mut client, live))) = (no_start, running(global)?) {
        if live.iter().any(|i| i.name == name) {
            say(global, &format!("{name} is running already; it is saved now."));
        } else {
            request(&mut client, Request::StartInstance { instance: cfg.clone() })
                .with_context(|| format!("saved {name}, but it did not start"))?;
            started = true;
        }
    }
    let state = match (started, cfg.autostart) {
        (true, true) => " and started it. It starts with Sonolux from now on",
        (true, false) => " and started it",
        (false, true) => ". It starts with Sonolux",
        (false, false) => "",
    };
    say(global, &format!("Saved {name} in {}{state}.", pretty_path(editor.path())));
    done(global, &cfg)
}

fn edit(global: &GlobalArgs, name: &str, settings: &[(String, String)]) -> Result<()> {
    let mut editor = load(global)?;
    let saved = editor.instance(name);
    let live = running(global)?;
    let status = live.as_ref().and_then(|(_, all)| all.iter().find(|i| i.name == name).cloned());
    if saved.is_none() && status.is_none() {
        let known: Vec<String> = editor.edited.effective_instances().into_iter().map(|i| i.name).collect();
        let known = if known.is_empty() { "none".to_owned() } else { known.join(", ") };
        bail!("no instance named {name:?} (saved: {known})");
    }
    let mut shown = None;
    let mode_changed = settings.iter().any(|(k, _)| k == "mode");
    if let Some(old) = &saved {
        let new = apply(old, settings)?;
        let before = editor.edited.clone();
        editor.put_instance(new.clone());
        check(&before, &editor.edited)?;
        save(&mut editor)?;
        say(global, &format!("Saved {name} in {}.", pretty_path(editor.path())));
        shown = Some(new);
    }
    if let (Some((mut client, _)), Some(status)) = (live, &status) {
        match (&status.config, mode_changed) {
            // In place: what it shows and this session's choices stay.
            (Some(cfg), false) => {
                let new = apply(cfg, settings)?;
                let req = Request::UpdateInstance { instance: new.clone(), saved: saved.is_some() };
                request(&mut client, req)?;
                if saved.is_none() {
                    say(global, &format!("Changed {name} until it stops (it is not in the config file)."));
                }
                shown.get_or_insert(new);
            }
            _ => match &shown {
                Some(new) if mode_changed => {
                    request(&mut client, Request::StopInstance { name: name.to_owned() })?;
                    request(&mut client, Request::StartInstance { instance: new.clone() })?;
                }
                // Windows and full screen follow the file.
                Some(_) => {
                    if let Some(note) = reload_running(global)? {
                        say(global, &note);
                    }
                }
                None => bail!("{name} is not in the config file; close it and start one with other settings"),
            },
        }
    }
    match shown {
        Some(cfg) => done(global, &cfg),
        None => Ok(()),
    }
}

fn remove(global: &GlobalArgs, name: &str) -> Result<()> {
    let mut editor = load(global)?;
    let saved = editor.instance(name).is_some();
    let live = running(global)?;
    let on = live.as_ref().is_some_and(|(_, all)| all.iter().any(|i| i.name == name));
    if !saved && !on {
        bail!("no instance named {name:?} (see `sonolux instance list`)");
    }
    if saved {
        editor.remove_instance(name);
        save(&mut editor)?;
        say(global, &format!("Removed {name} from {}.", pretty_path(editor.path())));
    }
    if let (Some((mut client, _)), true) = (live, on) {
        request(&mut client, Request::StopInstance { name: name.to_owned() })?;
        say(global, &format!("Closed {name}."));
    }
    if saved && editor.edited.effective_instances().is_empty() {
        say(
            global,
            "Nothing starts with Sonolux now. `sonolux start` shows the default visualizer, \
             `sonolux instance add NAME` makes a new one.",
        );
    }
    if global.json {
        println!("{}", serde_json::json!({ "removed": name }));
    }
    Ok(())
}
