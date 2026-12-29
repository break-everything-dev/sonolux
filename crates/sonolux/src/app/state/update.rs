//! Changing a running instance's settings in place: from a config reload
//! (`sync_config_instances`) and from [`Request::UpdateInstance`] (the
//! control panel's Edit form).
//!
//! Both go through [`AppState::reopen_if_needed`] and
//! [`AppState::apply_settings`]: surfaces are recreated only when the
//! placement changed, so an opacity or halo change does not even blink.
//!
//! [`Request::UpdateInstance`]: sonolux_core::ipc::Request::UpdateInstance

use sonolux_core::config::{InstanceConfig, Mode};
use sonolux_core::ipc::{ErrorKind, Event, Response};

use super::{needs_new_surfaces, AppState, Host, HostError, Origin, TransitionKind};
use crate::app::ipc_server::error;

impl AppState {
    /// Recreate instance `idx`'s surfaces for `new` if its placement differs
    /// from `old`. On failure the instance is left without surfaces.
    pub(super) fn reopen_if_needed(
        &mut self,
        idx: usize,
        old: &InstanceConfig,
        new: &InstanceConfig,
        host: &mut dyn Host,
    ) -> Result<(), HostError> {
        if !needs_new_surfaces(old, new) {
            return Ok(());
        }
        let name = self.instances[idx].0.name().to_owned();
        host.close(&name);
        let opened = host.open(new);
        self.instances[idx].0.outputs = opened.as_ref().map_or_else(|_| Vec::new(), Clone::clone);
        opened.map(|_| ())
    }

    /// Take over `new`'s other settings: opacity, background, a changed
    /// palette and a changed kept preset. `old` is the configuration before the change.
    pub(super) fn apply_settings(&mut self, idx: usize, old: &InstanceConfig, new: &InstanceConfig) {
        if old.opacity != new.opacity {
            self.set_opacity(idx, new.opacity);
        }
        let inst = &mut self.instances[idx].0;
        if old.background_image != new.background_image {
            inst.background_error = None;
        }
        inst.cfg = new.clone();
        let palette = new.palette_or(&self.config.render).to_owned();
        if old.palette != new.palette && inst.palette() != palette {
            inst.set_palette(&palette);
            let instance = inst.name().to_owned();
            self.bus.publish(Event::PaletteChanged { instance, palette });
        }
        if old.preset != new.preset {
            if let Some(p) = new.preset.clone().filter(|p| self.library.get(p).is_some()) {
                self.switch(idx, &p, TransitionKind::Cut);
            }
        }
    }

    /// [`sonolux_core::ipc::Request::UpdateInstance`].
    pub(super) fn update_instance(
        &mut self,
        mut new: InstanceConfig,
        saved: bool,
        host: &mut dyn Host,
    ) -> Response {
        let Some(idx) = self.index_of(&new.name) else {
            return error(ErrorKind::NotFound, format!("no instance named {:?}", new.name));
        };
        let old = self.instances[idx].0.cfg.clone();
        if new.mode != old.mode || old.mode == Mode::Stream {
            return error(
                ErrorKind::InvalidArgument,
                format!(
                    "{:?} is a {:?} instance; only its settings can change, not its mode",
                    new.name, old.mode
                ),
            );
        }
        let problems = new.problems();
        if !problems.is_empty() {
            return error(ErrorKind::InvalidArgument, problems.join("; "));
        }
        if let Some(p) = new.preset.as_deref().filter(|p| self.library.get(p).is_none()) {
            return error(ErrorKind::NotFound, format!("unknown preset {p:?}"));
        }
        new.autostart = old.autostart;
        if let Err(e) = self.reopen_if_needed(idx, &old, &new, host) {
            // Put the previous surfaces back rather than leave it blank.
            if let Err(back) = self.reopen_if_needed(idx, &new, &old, host) {
                tracing::error!("instance {:?}: cannot restore it either: {}", new.name, back.message);
            }
            return error(e.kind, format!("{} (the previous settings are kept)", e.message));
        }
        // Not through `apply_settings`'s opacity check: a session opacity
        // (`sonolux opacity`) may differ from the configured one.
        let opacity = new.opacity;
        self.apply_settings(idx, &old, &new);
        self.set_opacity(idx, opacity);
        let config = self.config.clone();
        let inst = &mut self.instances[idx].0;
        if old.preset != new.preset && new.preset.is_none() {
            // No longer kept: the playlist takes over again.
            inst.cfg.preset = old.preset.clone();
            inst.set_kept(None, &config);
        }
        // What the edit says is the truth now, for the file too (`saved`):
        // no session choice is left to defend against a reload.
        inst.layer_override = None;
        inst.config_layer = None;
        inst.preset_chosen = false;
        inst.config_preset = None;
        self.instances[idx].1 = if saved && self.opts.daemon { Origin::Config } else { Origin::AdHoc };
        self.mirror_file(&new, saved);
        tracing::info!("instance {:?}: settings changed", new.name);
        Response::Ok
    }

    /// Keep the daemon's copy of the config file in step with what the
    /// client wrote: the instance is in it with `cfg`, or not at all.
    fn mirror_file(&mut self, cfg: &InstanceConfig, saved: bool) {
        if !saved {
            self.config.remove_instance(&cfg.name);
            return;
        }
        self.config.make_instances_explicit();
        let list = &mut self.config.instances;
        match list.iter_mut().find(|c| c.name == cfg.name) {
            Some(entry) => {
                let autostart = entry.autostart;
                *entry = cfg.clone();
                entry.autostart = autostart;
            }
            None => list.push(InstanceConfig { autostart: true, ..cfg.clone() }),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use sonolux_core::config::{Anchor, Dimension, InstanceConfig, Layer, Mode};
    use sonolux_core::ipc::{ErrorKind, Request, Response};

    use super::super::tests::{config, state_with, FakeHost};
    use super::super::{AppState, Origin};

    fn desktop(state: &AppState) -> InstanceConfig {
        *state.instance("desktop").unwrap().status(state.library(), Instant::now()).config.unwrap()
    }

    /// A daemon running the configured `desktop` instance.
    fn started() -> (AppState, FakeHost) {
        let mut cfg = config();
        cfg.instances = vec![InstanceConfig::default()];
        let mut state = state_with(cfg, true);
        let mut host = FakeHost::default();
        state.start_configured(&mut host);
        (state, host)
    }

    #[test]
    fn status_reports_the_settings_and_an_edit_changes_them_in_place() {
        let (mut state, mut host) = started();
        let mut edit = desktop(&state);
        assert_eq!(edit.name, "desktop");
        // Opacity and halo only: no new surfaces.
        edit.opacity = 0.5;
        edit.backdrop = 0.4;
        let r = state.handle(Request::UpdateInstance { instance: edit.clone(), saved: true }, &mut host);
        assert_eq!(r, Response::Ok);
        assert!(host.closed.is_empty(), "nothing to reopen: {:?}", host.closed);
        assert_eq!((desktop(&state).opacity, desktop(&state).backdrop), (0.5, 0.4));
        // Placement and layer: the surfaces are recreated once.
        edit.anchor = Anchor::Fill;
        edit.width = Dimension::Full;
        edit.height = Dimension::Full;
        edit.layer = Layer::Overlay;
        let r = state.handle(Request::UpdateInstance { instance: edit, saved: true }, &mut host);
        assert_eq!(r, Response::Ok);
        assert_eq!(host.closed, vec!["desktop"]);
        let now = desktop(&state);
        assert_eq!((now.anchor, now.layer), (Anchor::Fill, Layer::Overlay));
        let inst = state.instance("desktop").unwrap();
        assert_eq!((inst.layer_override, inst.config_layer), (None, None), "no session choice left");
        // The daemon's copy of the file follows, so a reload of that file
        // changes nothing.
        assert_eq!(state.config.instances[0].layer, Layer::Overlay);
        assert!(state.config.instances[0].autostart);
    }

    #[test]
    fn unsaving_makes_it_a_session_instance_and_saving_a_configured_one() {
        let (mut state, mut host) = started();
        let edit = desktop(&state);
        state.handle(Request::UpdateInstance { instance: edit.clone(), saved: false }, &mut host);
        assert_eq!(state.instances[0].1, Origin::AdHoc);
        assert!(state.config.instances.iter().all(|c| c.name != "desktop"));
        state.handle(Request::UpdateInstance { instance: edit, saved: true }, &mut host);
        assert_eq!(state.instances[0].1, Origin::Config);

        // Started from the control panel without saving, then saved.
        let extra = InstanceConfig { name: "extra".into(), ..InstanceConfig::default() };
        state.start(extra.clone(), &mut host).unwrap();
        let idx = state.index_of("extra").unwrap();
        assert_eq!(state.instances[idx].1, Origin::AdHoc);
        state.handle(Request::UpdateInstance { instance: extra, saved: true }, &mut host);
        assert_eq!(state.instances[idx].1, Origin::Config);
        assert!(state.config.instances.iter().any(|c| c.name == "extra" && c.autostart));
    }

    #[test]
    fn a_failed_edit_keeps_the_previous_settings_and_bad_ones_are_refused() {
        let (mut state, mut host) = started();
        let before = desktop(&state);
        let mut edit = before.clone();
        edit.anchor = Anchor::Top;
        host.fail_open = true;
        let r = state.handle(Request::UpdateInstance { instance: edit, saved: true }, &mut host);
        assert!(
            matches!(&r, Response::Error { message, .. } if message.contains("previous settings")),
            "{r:?}"
        );
        assert_eq!(desktop(&state).anchor, before.anchor);
        host.fail_open = false;

        let unknown = InstanceConfig { name: "nope".into(), ..before.clone() };
        let r = state.handle(Request::UpdateInstance { instance: unknown, saved: false }, &mut host);
        assert!(matches!(r, Response::Error { kind: ErrorKind::NotFound, .. }), "{r:?}");
        let window = InstanceConfig { mode: Mode::Window, ..before.clone() };
        let r = state.handle(Request::UpdateInstance { instance: window, saved: false }, &mut host);
        assert!(matches!(r, Response::Error { kind: ErrorKind::InvalidArgument, .. }), "{r:?}");
        let hostile = InstanceConfig { opacity: f32::NAN, width: Dimension::Percent(-5.0), ..before.clone() };
        let r = state.handle(Request::UpdateInstance { instance: hostile, saved: false }, &mut host);
        assert!(matches!(r, Response::Error { kind: ErrorKind::InvalidArgument, .. }), "{r:?}");
        let ghost = InstanceConfig { preset: Some("no-such-preset".into()), ..before };
        let r = state.handle(Request::UpdateInstance { instance: ghost, saved: false }, &mut host);
        assert!(matches!(r, Response::Error { kind: ErrorKind::NotFound, .. }), "{r:?}");
    }
}
