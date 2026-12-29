//! Editing `config.toml` without losing anything the user wrote.
//!
//! Tools edit a typed [`Config`], but serialising it would drop comments,
//! formatting and keys this version doesn't know (from newer versions or
//! typos the user wants to keep). So saving is a three-way merge:
//!
//! 1. diff the config as loaded (`baseline`) against the edited one, as TOML
//!    values, giving a list of changed keys;
//! 2. re-read the file from disk (it may have changed meanwhile) and apply
//!    only those changes to its syntax tree with `toml_edit`;
//! 3. validate the result with [`Config::from_toml`] and write it atomically.
//!
//! Untouched keys, comments and unknown settings survive byte for byte.
//! `[[instance]]` tables are matched by `name`, so unknown keys inside an
//! instance survive edits to that instance too.
//!
//! This is the only config writer: [`Config::save`] and the control panel
//! both use it.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, Value};

use crate::config::{Config, InstanceConfig};
use crate::preset::{ParamSpec, ParamValue};

/// A step in a key path.
#[derive(Debug, Clone, PartialEq)]
enum Seg {
    /// A table key.
    Key(String),
    /// An element of an array of tables, identified by its `name`.
    Named(String),
}

/// One change to apply to the document.
#[derive(Debug, Clone, PartialEq)]
enum Change {
    /// Set (or add) the value at a path.
    Set(Vec<Seg>, toml::Value),
    /// Remove the key at a path.
    Remove(Vec<Seg>),
    /// Append a table to the array of tables at a path.
    Push(Vec<Seg>, toml::Table),
    /// Remove the named table from the array of tables at a path.
    RemoveNamed(Vec<Seg>, String),
}

/// Errors while loading or saving. The message is meant for humans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// The file on disk is not valid; it is left untouched.
    Invalid(String),
    /// Reading or writing failed.
    Io(String),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(m) | Self::Io(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for EditError {}

/// The config being edited, plus the version it was loaded as.
#[derive(Debug, Clone)]
pub struct ConfigEditor {
    path: PathBuf,
    baseline: Config,
    /// The edited configuration; change fields directly, then [`ConfigEditor::save`].
    pub edited: Config,
}

impl ConfigEditor {
    /// Load `path` (a missing file means defaults).
    pub fn load(path: &Path) -> Result<Self, EditError> {
        let config = Config::load(path).map_err(|e| EditError::Invalid(e.to_string()))?;
        Ok(Self { path: path.to_owned(), baseline: config.clone(), edited: config })
    }

    /// The file being edited.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Unsaved edits?
    pub fn is_dirty(&self) -> bool {
        self.baseline != self.edited
    }

    /// Write the edits into the file on disk, keeping everything else.
    /// Returns `false` when there was nothing to save.
    pub fn save(&mut self) -> Result<bool, EditError> {
        if !self.is_dirty() {
            return Ok(false);
        }
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(EditError::Io(format!("Can't read {}: {e}", self.path.display()))),
        };
        let merged = merge_into(&text, &self.baseline, &self.edited)?;
        write_atomically(&self.path, &merged)?;
        let saved = Config::from_toml(&merged).map_err(|e| EditError::Invalid(e.to_string()))?;
        self.baseline = saved.clone();
        self.edited = saved;
        Ok(true)
    }

    /// Re-read the file, dropping unsaved edits.
    pub fn reload(&mut self) -> Result<(), EditError> {
        *self = Self::load(&self.path)?;
        Ok(())
    }

    /// Add an instance to the config so the daemon starts it at launch.
    ///
    /// With no `[[instance]]` tables the daemon runs one default desktop
    /// instance; writing the first table would silently drop it, so it is
    /// written out explicitly first.
    pub fn add_instance(&mut self, instance: InstanceConfig) {
        self.edited.make_instances_explicit();
        self.edited.instances.retain(|i| i.name != instance.name);
        self.edited.instances.push(instance);
    }

    /// Set an instance's `backdrop` (see [`InstanceConfig::backdrop`]),
    /// writing out the implicit default instance first if need be. Returns
    /// `false` when no instance has that name.
    pub fn set_backdrop(&mut self, name: &str, backdrop: f32) -> bool {
        self.edited.make_instances_explicit();
        match self.edited.instances.iter_mut().find(|i| i.name == name) {
            Some(instance) => {
                instance.backdrop = backdrop.clamp(0.0, 1.0);
                true
            }
            None => false,
        }
    }

    /// Set an instance's stacking layer ("on top", "on the desktop"...).
    /// Like [`Self::set_backdrop`], the implicit default instance is written
    /// out first. Returns `false` if no instance has that name.
    pub fn set_layer(&mut self, name: &str, layer: crate::config::Layer) -> bool {
        self.edited.make_instances_explicit();
        match self.edited.instances.iter_mut().find(|i| i.name == name) {
            Some(instance) => {
                instance.layer = layer;
                true
            }
            None => false,
        }
    }

    /// Keep `preset` on an instance (its `preset` key), or with `None` let
    /// the playlist rotate again. The implicit default instance is written
    /// out first. Returns `false` if no instance has that name.
    pub fn set_kept_preset(&mut self, name: &str, preset: Option<String>) -> bool {
        self.edited.make_instances_explicit();
        match self.edited.instances.iter_mut().find(|i| i.name == name) {
            Some(instance) => {
                instance.preset = preset;
                true
            }
            None => false,
        }
    }

    /// Set (or with `None`, remove) an instance's background image and,
    /// when given, its fit. The implicit default instance is written out
    /// first. Returns `false` if no instance has that name.
    pub fn set_background(
        &mut self,
        name: &str,
        image: Option<String>,
        fit: Option<crate::config::BackgroundFit>,
    ) -> bool {
        self.edited.make_instances_explicit();
        match self.edited.instances.iter_mut().find(|i| i.name == name) {
            Some(instance) => {
                instance.background_image = image;
                if let Some(fit) = fit {
                    instance.background_fit = fit;
                }
                true
            }
            None => false,
        }
    }

    /// Replace the instance with `instance`'s name by `instance`, in place
    /// (its position in the file stays), or add it if there is none. Like
    /// [`Self::add_instance`], the implicit default instance is written out
    /// first.
    pub fn put_instance(&mut self, instance: InstanceConfig) {
        self.edited.make_instances_explicit();
        match self.edited.instances.iter_mut().find(|i| i.name == instance.name) {
            Some(slot) => *slot = instance,
            None => self.edited.instances.push(instance),
        }
    }

    /// The instance called `name` as the file has it (the implicit default
    /// instance counts), if any.
    pub fn instance(&self, name: &str) -> Option<InstanceConfig> {
        self.edited.effective_instances().into_iter().find(|i| i.name == name)
    }

    /// Remove an instance from the config (see [`Config::remove_instance`]).
    pub fn remove_instance(&mut self, name: &str) {
        self.edited.remove_instance(name);
    }

    /// The palette saved for an instance: its own, else `render.palette`.
    /// `None` if no instance has that name.
    pub fn saved_palette(&self, name: &str) -> Option<String> {
        self.instance(name).map(|i| i.palette_or(&self.edited.render).to_owned())
    }

    /// Save an instance's palette. The one from `render.palette` is not
    /// written down: the instance goes on following that setting. The
    /// implicit default instance is written out first if need be. Returns
    /// `false` if no instance has that name.
    pub fn set_palette(&mut self, name: &str, palette: &str) -> bool {
        let Some(current) = self.instance(name) else { return false };
        let palette = (palette != self.edited.render.palette).then(|| palette.to_owned());
        if current.palette != palette {
            self.edited.make_instances_explicit();
            for instance in self.edited.instances.iter_mut().filter(|i| i.name == name) {
                instance.palette.clone_from(&palette);
            }
        }
        true
    }

    /// The saved value of each of a preset's parameters: what the file says,
    /// else the preset's default.
    pub fn saved_params(&self, preset: &str, specs: &[ParamSpec]) -> Vec<(String, ParamValue)> {
        let saved = self.edited.presets.get(preset);
        specs
            .iter()
            .map(|spec| {
                let own = saved.and_then(|t| t.get(&spec.id)).and_then(|v| spec.coerce(v).ok());
                (spec.id.clone(), own.unwrap_or_else(|| spec.default_value()))
            })
            .collect()
    }

    /// Save the values of a preset's parameters. Those that are the preset's
    /// defaults are not written down.
    pub fn save_params(&mut self, preset: &str, specs: &[ParamSpec], values: &[(String, ParamValue)]) {
        self.clear_preset_overrides(preset);
        let changed: Vec<_> = values
            .iter()
            .filter(|(id, v)| {
                let spec = specs.iter().find(|s| &s.id == id);
                spec.is_some_and(|s| s.coerce(v).is_ok_and(|v| v != s.default_value()))
            })
            .cloned()
            .collect();
        if !changed.is_empty() {
            self.set_preset_overrides(preset, changed);
        }
    }

    /// Remember parameter values for a preset (`[presets.<id>]`).
    pub fn set_preset_overrides(
        &mut self,
        preset: &str,
        values: impl IntoIterator<Item = (String, ParamValue)>,
    ) {
        let table = self.edited.presets.entry(preset.to_owned()).or_default();
        table.extend(values);
    }

    /// Forget all saved parameter values for a preset.
    pub fn clear_preset_overrides(&mut self, preset: &str) {
        self.edited.presets.remove(preset);
    }
}

/// Replace the file at `path` with `text` atomically: write a temporary file
/// next to it, flush it to disk, then rename it over the original.
///
/// A symlinked config (dotfile managers) is followed, so the link survives
/// and its target is updated; the original file's permissions are kept.
pub fn write_atomically(path: &Path, text: &str) -> Result<(), EditError> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let io = |e: std::io::Error| EditError::Io(format!("Can't write {}: {e}", target.display()));
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let tmp = target.with_extension("toml.tmp");
    let result = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        if let Ok(meta) = std::fs::metadata(&target) {
            file.set_permissions(meta.permissions())?;
        }
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(io)
}

/// Apply the differences between `before` and `after` to the TOML `text`
/// (which must be a valid config), keeping everything else in it.
pub fn merge_into(text: &str, before: &Config, after: &Config) -> Result<String, EditError> {
    Config::from_toml(text).map_err(|e| {
        EditError::Invalid(format!("The config file has an error, so it was left untouched: {e}"))
    })?;
    let mut doc: DocumentMut =
        text.parse().map_err(|e| EditError::Invalid(format!("The config file is not valid TOML: {e}")))?;
    let to_table = |c: &Config| {
        toml::Table::try_from(c).map_err(|e| EditError::Invalid(format!("Can't serialise the config: {e}")))
    };
    let mut changes = Vec::new();
    diff_tables(&mut Vec::new(), &to_table(before)?, &to_table(after)?, &mut changes);
    let instance_defaults = toml::Table::try_from(InstanceConfig::default()).unwrap_or_default();
    for change in changes {
        let change = match change {
            // New [[instance]] tables list only what differs from the defaults,
            // like a hand-written config would; where it sits is always written,
            // so a later change of the default never moves an instance.
            Change::Push(path, table) if path == [Seg::Key("instance".into())] => {
                Change::Push(path, strip_defaults(table, &instance_defaults, &["name", "mode", "layer"]))
            }
            other => other,
        };
        apply(doc.as_table_mut(), change);
    }
    let out = doc.to_string();
    Config::from_toml(&out).map_err(|e| EditError::Invalid(format!("The edited config is invalid: {e}")))?;
    Ok(out)
}

/// Drop keys whose value equals the default, except `keep`.
fn strip_defaults(table: toml::Table, defaults: &toml::Table, keep: &[&str]) -> toml::Table {
    table.into_iter().filter(|(k, v)| keep.contains(&k.as_str()) || defaults.get(k) != Some(v)).collect()
}

fn diff_tables(path: &mut Vec<Seg>, old: &toml::Table, new: &toml::Table, out: &mut Vec<Change>) {
    for (key, nv) in new {
        path.push(Seg::Key(key.clone()));
        match old.get(key) {
            None => out.push(Change::Set(path.clone(), nv.clone())),
            Some(ov) if ov == nv => {}
            Some(ov) => diff_values(path, ov, nv, out),
        }
        path.pop();
    }
    for key in old.keys().filter(|k| !new.contains_key(*k)) {
        let mut p = path.clone();
        p.push(Seg::Key(key.clone()));
        out.push(Change::Remove(p));
    }
}

/// Names of an array whose elements are all tables with a unique string `name`.
fn named_tables(values: &[toml::Value]) -> Option<Vec<(&str, &toml::Table)>> {
    let named: Vec<(&str, &toml::Table)> = values
        .iter()
        .map(|v| {
            let t = v.as_table()?;
            Some((t.get("name")?.as_str()?, t))
        })
        .collect::<Option<_>>()?;
    let mut names: Vec<&str> = named.iter().map(|(n, _)| *n).collect();
    names.sort_unstable();
    names.dedup();
    (names.len() == named.len()).then_some(named)
}

fn diff_values(path: &mut Vec<Seg>, old: &toml::Value, new: &toml::Value, out: &mut Vec<Change>) {
    match (old, new) {
        (toml::Value::Table(o), toml::Value::Table(n)) => diff_tables(path, o, n, out),
        (toml::Value::Array(o), toml::Value::Array(n)) => match (named_tables(o), named_tables(n)) {
            (Some(o), Some(n)) => {
                for (name, nt) in &n {
                    match o.iter().find(|(on, _)| on == name) {
                        Some((_, ot)) => {
                            path.push(Seg::Named((*name).to_owned()));
                            diff_tables(path, ot, nt, out);
                            path.pop();
                        }
                        None => out.push(Change::Push(path.clone(), (*nt).clone())),
                    }
                }
                for (name, _) in o.iter().filter(|(on, _)| !n.iter().any(|(nn, _)| nn == on)) {
                    out.push(Change::RemoveNamed(path.clone(), (*name).to_owned()));
                }
            }
            _ => out.push(Change::Set(path.clone(), new.clone())),
        },
        _ => out.push(Change::Set(path.clone(), new.clone())),
    }
}

/// Resolve `path` to a table, following `Named` segments into arrays of tables.
fn resolve<'a>(root: &'a mut Table, path: &[Seg]) -> Option<&'a mut dyn toml_edit::TableLike> {
    let mut current: &mut dyn toml_edit::TableLike = root;
    let mut i = 0;
    while i < path.len() {
        match (&path[i], path.get(i + 1)) {
            (Seg::Key(key), Some(Seg::Named(name))) => {
                let array = current.get_mut(key)?.as_array_of_tables_mut()?;
                let idx = array.iter().position(|t| t.get("name").and_then(Item::as_str) == Some(name))?;
                current = array.get_mut(idx)?;
                i += 2;
            }
            (Seg::Key(key), _) => {
                if current.get(key).is_none() {
                    let mut t = Table::new();
                    t.set_implicit(true);
                    current.insert(key, Item::Table(t));
                }
                current = current.get_mut(key)?.as_table_like_mut()?;
                i += 1;
            }
            (Seg::Named(_), _) => return None,
        }
    }
    Some(current)
}

fn split_last(path: &[Seg]) -> Option<(&[Seg], &str)> {
    match path.split_last()? {
        (Seg::Key(k), parent) => Some((parent, k.as_str())),
        (Seg::Named(_), _) => None,
    }
}

fn apply(root: &mut Table, change: Change) {
    match change {
        Change::Set(path, value) => {
            let Some((parent, key)) = split_last(&path) else { return };
            let Some(table) = resolve(root, parent) else { return };
            match table.get_mut(key) {
                // Keep the comment/whitespace decoration of an existing value.
                Some(Item::Value(existing)) if !matches!(value, toml::Value::Table(_)) => {
                    let decor = existing.decor().clone();
                    *existing = to_edit_value(&value);
                    *existing.decor_mut() = decor;
                }
                _ => {
                    table.insert(key, to_item(&value));
                }
            }
        }
        Change::Remove(path) => {
            let Some((parent, key)) = split_last(&path) else { return };
            if let Some(table) = resolve(root, parent) {
                table.remove(key);
            }
        }
        Change::Push(path, value) => {
            let Some((parent, key)) = split_last(&path) else { return };
            let Some(table) = resolve(root, parent) else { return };
            let is_aot = table.get(key).is_some_and(Item::is_array_of_tables);
            if !is_aot {
                table.insert(key, Item::ArrayOfTables(ArrayOfTables::new()));
            }
            if let Some(array) = table.get_mut(key).and_then(Item::as_array_of_tables_mut) {
                array.push(to_table(&value));
            }
        }
        Change::RemoveNamed(path, name) => {
            let Some((parent, key)) = split_last(&path) else { return };
            let Some(table) = resolve(root, parent) else { return };
            if let Some(array) = table.get_mut(key).and_then(Item::as_array_of_tables_mut) {
                let idx =
                    array.iter().position(|t| t.get("name").and_then(Item::as_str) == Some(name.as_str()));
                if let Some(idx) = idx {
                    array.remove(idx);
                }
                if array.is_empty() {
                    table.remove(key);
                }
            }
        }
    }
}

/// `toml` serialises `f32` fields by widening to `f64` (0.35 becomes
/// 0.3499999940395355). Every float in [`Config`] is an `f32`, so print the
/// shortest `f32` representation instead.
fn tidy_float(f: f64) -> f64 {
    let short = (f as f32).to_string();
    short.parse().unwrap_or(f)
}

fn to_edit_value(v: &toml::Value) -> Value {
    match v {
        toml::Value::String(s) => Value::from(s.as_str()),
        toml::Value::Integer(i) => Value::from(*i),
        toml::Value::Float(f) => Value::from(tidy_float(*f)),
        toml::Value::Boolean(b) => Value::from(*b),
        // The config schema has no datetimes; keep their text if one ever appears.
        toml::Value::Datetime(d) => Value::from(d.to_string()),
        toml::Value::Array(a) => Value::Array(a.iter().map(to_edit_value).collect()),
        toml::Value::Table(t) => {
            let mut inline = toml_edit::InlineTable::new();
            for (k, v) in t {
                inline.insert(k, to_edit_value(v));
            }
            Value::InlineTable(inline)
        }
    }
}

fn to_table(t: &toml::Table) -> Table {
    let mut table = Table::new();
    for (k, v) in t {
        table.insert(k, to_item(v));
    }
    table
}

fn to_item(v: &toml::Value) -> Item {
    match v {
        toml::Value::Table(t) => Item::Table(to_table(t)),
        toml::Value::Array(a) if !a.is_empty() && a.iter().all(toml::Value::is_table) => {
            let mut aot = ArrayOfTables::new();
            for t in a.iter().filter_map(toml::Value::as_table) {
                aot.push(to_table(t));
            }
            Item::ArrayOfTables(aot)
        }
        other => Item::Value(to_edit_value(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Anchor, AudioBackendKind, Dimension};
    use crate::preset::ParamKind;

    const USER_FILE: &str = r#"# My Sonolux setup
future_option = "keep me"   # unknown to this version

[render]
fps = 30 # laptop
render_scale = 0.75
mystery = 1

[[instance]]
name = "bar"
anchor = "top"
height = 120
note = "unknown key inside an instance"

[presets.aurora]
speed = 1.5
"#;

    fn edit(text: &str, f: impl FnOnce(&mut Config)) -> String {
        let before = Config::from_toml(text).unwrap();
        let mut after = before.clone();
        f(&mut after);
        merge_into(text, &before, &after).unwrap()
    }

    #[test]
    fn untouched_file_is_unchanged() {
        assert_eq!(edit(USER_FILE, |_| {}), USER_FILE);
    }

    #[test]
    fn scalar_edit_keeps_comments_and_unknown_keys() {
        let out = edit(USER_FILE, |c| c.render.fps = 60);
        assert!(out.contains("fps = 60 # laptop"), "{out}");
        assert!(out.contains("# My Sonolux setup"));
        assert!(out.contains("future_option = \"keep me\"   # unknown to this version"));
        assert!(out.contains("mystery = 1"));
        assert!(out.contains("note = \"unknown key inside an instance\""));
        assert_eq!(Config::from_toml(&out).unwrap().render.fps, 60);
    }

    #[test]
    fn floats_are_written_short() {
        let out = edit("", |c| c.analysis.sensitivity = 1.35);
        assert!(out.contains("sensitivity = 1.35"), "{out}");
        assert!(out.contains("[analysis]"));
    }

    #[test]
    fn new_sections_and_options_round_trip() {
        let out = edit(USER_FILE, |c| {
            c.audio.backend = AudioBackendKind::Pulse;
            c.audio.device = Some("alsa_output.monitor".into());
            c.render.post.bloom = Some(0.6);
        });
        let cfg = Config::from_toml(&out).unwrap();
        assert_eq!(cfg.audio.backend, AudioBackendKind::Pulse);
        assert_eq!(cfg.audio.device.as_deref(), Some("alsa_output.monitor"));
        assert_eq!(cfg.render.post.bloom, Some(0.6));
        // Back to "use the preset's bloom": the key disappears.
        let out2 = {
            let before = cfg.clone();
            let mut after = cfg.clone();
            after.render.post.bloom = None;
            merge_into(&out, &before, &after).unwrap()
        };
        assert!(!out2.contains("bloom"), "{out2}");
        assert!(out2.contains("future_option"));
    }

    #[test]
    fn instances_are_matched_by_name() {
        let out = edit(USER_FILE, |c| {
            c.instances[0].anchor = Anchor::Bottom;
            c.instances.push(InstanceConfig {
                name: "corner".into(),
                anchor: Anchor::BottomRight,
                width: Dimension::Px(400),
                ..InstanceConfig::default()
            });
        });
        let cfg = Config::from_toml(&out).unwrap();
        assert_eq!(cfg.instances.len(), 2);
        assert_eq!(cfg.instances[0].anchor, Anchor::Bottom);
        assert_eq!(cfg.instances[1].name, "corner");
        assert!(out.contains("note = \"unknown key inside an instance\""), "{out}");

        let out = edit(&out, |c| c.instances.retain(|i| i.name != "bar"));
        let cfg = Config::from_toml(&out).unwrap();
        assert_eq!(cfg.instances.len(), 1);
        assert_eq!(cfg.instances[0].name, "corner");
        assert!(!out.contains("note ="));
    }

    #[test]
    fn preset_overrides_are_added_and_cleared() {
        let out = edit(USER_FILE, |c| {
            c.presets.entry("bars".into()).or_default().insert("mirror".into(), ParamValue::Bool(true));
            c.presets.get_mut("aurora").unwrap().insert("speed".into(), ParamValue::Float(2.0));
        });
        let cfg = Config::from_toml(&out).unwrap();
        assert_eq!(cfg.presets["bars"]["mirror"], ParamValue::Bool(true));
        assert_eq!(cfg.presets["aurora"]["speed"], ParamValue::Float(2.0));
        assert!(!out.contains("[presets]\n"), "intermediate table stays implicit: {out}");
        let out = edit(&out, |c| {
            c.presets.remove("aurora");
        });
        assert!(!out.contains("aurora"), "{out}");
        assert!(out.contains("[presets.bars]"));
    }

    #[test]
    fn invalid_files_are_left_alone() {
        let before = Config::default();
        let mut after = before.clone();
        after.render.fps = 30;
        assert!(merge_into("[render]\nfps = 0\n", &before, &after).is_err());
        assert!(merge_into("this is = = not toml", &before, &after).is_err());
    }

    #[test]
    fn editor_saves_three_way() {
        let dir = std::env::temp_dir().join(format!("sonolux-gui-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, USER_FILE).unwrap();

        let mut editor = ConfigEditor::load(&path).unwrap();
        assert!(!editor.save().unwrap(), "nothing to save");
        editor.edited.playlist.shuffle = false;
        // Someone edits the file meanwhile; their change must survive ours.
        let external = USER_FILE.replace("render_scale = 0.75", "render_scale = 0.5");
        std::fs::write(&path, external).unwrap();
        assert!(editor.save().unwrap());
        let cfg = Config::load(&path).unwrap();
        assert!(!cfg.playlist.shuffle);
        assert_eq!(cfg.render.render_scale, 0.5);
        assert_eq!(editor.edited, cfg);
        assert!(!editor.is_dirty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn first_added_instance_keeps_the_default_one() {
        let dir = std::env::temp_dir().join(format!("sonolux-gui-inst-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        let mut editor = ConfigEditor::load(&path).unwrap();
        editor.add_instance(InstanceConfig { name: "top".into(), anchor: Anchor::Top, ..Default::default() });
        editor.save().unwrap();
        let cfg = Config::load(&path).unwrap();
        let names: Vec<&str> = cfg.instances.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["desktop", "top"]);
        assert_eq!(cfg.instances[0], InstanceConfig::default());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("x11_window_type"), "defaults are not spelled out: {text}");
        assert!(text.contains("anchor = \"top\""), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_look_is_saved_with_only_what_differs() {
        let path = std::env::temp_dir().join(format!("sonolux-look-{}.toml", std::process::id()));
        std::fs::write(&path, "# mine\n[render]\npalette = \"aurora\"\n").unwrap();
        let spec = |id: &str, default| ParamSpec {
            id: id.into(),
            label: id.into(),
            kind: if matches!(default, ParamValue::Bool(_)) { ParamKind::Bool } else { ParamKind::Int },
            default,
            min: None,
            max: Some(256.0),
            step: None,
            description: None,
        };
        let specs = [spec("bars", ParamValue::Int(64)), spec("mirror", ParamValue::Bool(false))];
        let value = |bars, mirror| {
            vec![("bars".into(), ParamValue::Int(bars)), ("mirror".into(), ParamValue::Bool(mirror))]
        };
        let mut editor = ConfigEditor::load(&path).unwrap();
        assert_eq!(editor.saved_params("bars", &specs), value(64, false), "nothing saved: the defaults");
        assert_eq!(editor.saved_palette("desktop").as_deref(), Some("aurora"), "the one for all");

        editor.save_params("bars", &specs, &value(128, false));
        assert!(editor.set_palette("desktop", "ocean"));
        assert!(!editor.set_palette("nobody", "ocean"));
        editor.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# mine") && text.contains("bars = 128"), "{text}");
        assert!(text.contains("palette = \"ocean\"") && !text.contains("mirror"), "{text}");
        let mut editor = ConfigEditor::load(&path).unwrap();
        assert_eq!(editor.saved_params("bars", &specs), value(128, false));
        assert_eq!(editor.saved_palette("desktop").as_deref(), Some("ocean"));

        // Back to how it comes: nothing is left behind.
        editor.save_params("bars", &specs, &value(64, false));
        assert!(editor.set_palette("desktop", "aurora"));
        editor.save().unwrap();
        let cfg = Config::load(&path).unwrap();
        assert!(cfg.presets.get("bars").is_none_or(|t| t.is_empty()));
        assert_eq!(cfg.effective_instances()[0].palette, None, "follows the one for all again");
        // A value out of range in the file counts as what it is clamped to.
        std::fs::write(&path, "[presets.bars]\nbars = 999\nmirror = 7\n").unwrap();
        let editor = ConfigEditor::load(&path).unwrap();
        assert_eq!(editor.saved_params("bars", &specs), value(256, true));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn removing_the_last_instance_leaves_none() {
        // (file before, what the test removes)
        let explicit = "# mine\n[render]\nfps = 30\n\n[[instance]]\nname = \"bar\" # one\nheight = \"20%\"\n";
        for (text, name) in [("", "desktop"), ("# mine\n[render]\nfps = 30\n", "desktop"), (explicit, "bar")]
        {
            let path = std::env::temp_dir().join(format!("sonolux-remove-last-{}.toml", std::process::id()));
            std::fs::write(&path, text).unwrap();
            let mut editor = ConfigEditor::load(&path).unwrap();
            editor.remove_instance(name);
            assert!(editor.save().unwrap(), "{text:?}: something to save");
            let out = std::fs::read_to_string(&path).unwrap();
            let cfg = Config::from_toml(&out).unwrap();
            assert!(cfg.effective_instances().is_empty(), "{text:?} -> {out:?}");
            assert_eq!(out.contains("# mine"), text.contains("# mine"), "{out:?}");
            assert_eq!(cfg.render.fps, if text.is_empty() { 60 } else { 30 });

            // An instance added later is the only one.
            let mut editor = ConfigEditor::load(&path).unwrap();
            editor.add_instance(InstanceConfig { name: "new".into(), ..InstanceConfig::default() });
            editor.save().unwrap();
            let cfg = Config::load(&path).unwrap();
            let names: Vec<_> = cfg.effective_instances().into_iter().map(|i| i.name).collect();
            assert_eq!(names, ["new"]);
            std::fs::remove_file(&path).unwrap();
        }
        // Removing one that is not there changes nothing.
        let mut cfg = Config::default();
        cfg.remove_instance("ghost");
        assert_eq!(cfg.effective_instances(), Config::default().effective_instances());
    }

    #[test]
    fn put_instance_replaces_in_place_and_keeps_the_rest_of_the_file() {
        let dir = std::env::temp_dir().join(format!("sonolux-put-inst-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            &path,
            "# my visualizers\n[[instance]]\nname = \"desktop\"\n\n[[instance]]\nname = \"side\"\nanchor = \"left\"\n",
        )
        .unwrap();
        let mut editor = ConfigEditor::load(&path).unwrap();
        let mut desktop = editor.instance("desktop").unwrap();
        desktop.anchor = Anchor::Fill;
        desktop.layer = crate::config::Layer::Overlay;
        editor.put_instance(desktop);
        editor.save().unwrap();
        let cfg = Config::load(&path).unwrap();
        let names: Vec<&str> = cfg.instances.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["desktop", "side"], "same place in the file");
        assert_eq!(cfg.instances[0].anchor, Anchor::Fill);
        assert_eq!(cfg.instances[1].anchor, Anchor::Left);
        assert!(std::fs::read_to_string(&path).unwrap().contains("# my visualizers"));
        // A new name is added; the implicit default counts as in the file.
        let mut editor = ConfigEditor::load(&dir.join("none.toml")).unwrap();
        assert!(editor.instance("desktop").is_some());
        assert!(editor.instance("other").is_none());
        editor.put_instance(InstanceConfig { name: "other".into(), ..Default::default() });
        let names: Vec<String> = editor.edited.instances.iter().map(|i| i.name.clone()).collect();
        assert_eq!(names, ["desktop", "other"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn backdrop_of_the_implicit_default_instance_is_saved() {
        let dir = std::env::temp_dir().join(format!("sonolux-gui-backdrop-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        let mut editor = ConfigEditor::load(&path).unwrap();
        assert!(!editor.set_backdrop("nope", 0.5));
        assert!(editor.set_backdrop("desktop", 0.5));
        editor.save().unwrap();
        let cfg = Config::load(&path).unwrap();
        assert_eq!(cfg.instances.len(), 1);
        assert_eq!(cfg.instances[0].backdrop, 0.5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn layer_is_saved_in_plain_words() {
        use crate::config::Layer;
        let dir = std::env::temp_dir().join(format!("sonolux-gui-layer-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        let mut editor = ConfigEditor::load(&path).unwrap();
        assert!(!editor.set_layer("nope", Layer::Bottom));
        assert!(editor.set_layer("desktop", Layer::Bottom));
        editor.save().unwrap();
        assert_eq!(Config::load(&path).unwrap().instances[0].layer, Layer::Bottom);
        // Written out even when it is the default.
        assert!(editor.set_layer("desktop", Layer::Top));
        editor.save().unwrap();
        let mut fresh = ConfigEditor::load(&dir.join("other.toml")).unwrap();
        assert!(fresh.set_layer("desktop", Layer::Top));
        fresh.save().unwrap();
        assert!(std::fs::read_to_string(dir.join("other.toml")).unwrap().contains("layer = \"top\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_kept_preset_is_saved_and_removed() {
        let dir = std::env::temp_dir().join(format!("sonolux-keep-edit-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "# mine\n[[instance]]\nname = \"desktop\" # the main one\nopacity = 0.8\n")
            .unwrap();
        let mut editor = ConfigEditor::load(&path).unwrap();
        assert!(!editor.set_kept_preset("nope", Some("bars".into())));
        assert!(editor.set_kept_preset("desktop", Some("aurora".into())));
        editor.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("preset = \"aurora\"") && text.contains("# the main one"), "{text}");
        assert_eq!(Config::load(&path).unwrap().instances[0].preset.as_deref(), Some("aurora"));
        assert!(editor.set_kept_preset("desktop", None));
        editor.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("preset") && text.contains("opacity = 0.8"), "{text}");
        // The implicit default instance is written out first.
        let mut fresh = ConfigEditor::load(&dir.join("other.toml")).unwrap();
        assert!(fresh.set_kept_preset("desktop", Some("bars".into())));
        fresh.save().unwrap();
        assert_eq!(
            Config::load(&dir.join("other.toml")).unwrap().instances[0].preset.as_deref(),
            Some("bars")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
