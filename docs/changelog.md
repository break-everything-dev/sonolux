# Changelog

All notable changes to Sonolux are recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project aims to follow [Semantic Versioning](https://semver.org/) once it reaches 1.0.

## Unreleased

### Changed

* Desktop visualizers now sit on top of your windows by default (`layer = "top"`): transparent, click-through, and stepping aside for full-screen apps. Set `layer = "desktop"` for the old behaviour, behind your windows. This also applies to instances that earlier versions of the control panel saved without a `layer` key (it left out values equal to the old default).

### Added

* First public preview: 35 visualizations (7 classic, 5 retro, 23 modern; 17 of them desktop-ready) and 20 colour palettes.
* Desktop mode: transparent, click-through layer on X11 and Wayland (layer-shell, or XWayland on GNOME).
* Full-screen and window modes with keyboard and mouse control.
* The `sonolux` command line, background daemon and systemd user service, and the `sonolux-gui` control panel.
* PipeWire, PulseAudio, MPD FIFO, file and built-in test-song audio sources.
* `sonolux render` for stills, GIFs and videos without a display.
* User presets with hot reload, documented in this manual.
* `render.gpu` (`"auto"` or `"software"`), `--gpu` on every command (and `SONOLUX_GPU`), and a "Use the graphics card" toggle under Settings, Performance in the control panel. Changing it restarts the running visualizer in place and keeps its instances.
* Automatic fall-back: with `gpu = "auto"`, a GPU that cannot draw makes the visualizer continue on the CPU, and it returns to the GPU by itself once the GPU works again.
* Recovery from GPU resets: Sonolux asks for a robust OpenGL context, restarts in place after a reset, and moves to software rendering for a while if the GPU resets three times in ten minutes.
* Honest status: `sonolux status` has a Graphics line, an instance that cannot draw shows `no output` with the reason, and `sonolux run`, `daemon` and `render` exit with status 7 when nothing can draw (`run` used to exit 0 and show nothing).
* `sonolux doctor` checks what draws on screen, what `sonolux render` uses, whether a CPU fall-back exists, and what the running daemon draws on.
* `sonolux layer` to move desktop visualizers on top or onto the desktop while they run, `--layer` on `sonolux run` and `sonolux start`, and a *Position* choice (*On top*, *On the desktop*) on the control panel's Instances page.
* Plain-word layer names: `desktop`, `below` and `behind` for `bottom`; `above` and `on-top` for `top`; `wallpaper` for `background`.
* `sonolux status` shows `on top`, `desktop`, `overlay` or `wallpaper` for desktop visualizers, and `--json` has a `layer` for each instance.
* On X11, "on top" keeps clear of panels and docks (the work area), and without a window manager (or with a tiling one) it raises itself again over windows opened after it.
* The control panel now always writes `layer` into new `[[instance]]` tables, so a future change of the default cannot move your visualizers.
* Background pictures: `background_image` (an image file, or `"wallpaper"` for your desktop's wallpaper on Plasma and GNOME) and `background_fit` (`cover`, `contain`, `stretch`, `center`) draw a picture under the visuals, in every mode. `sonolux background` changes it while Sonolux runs (and saves it for configured instances), the control panel has a *Picture* row with a file chooser, and `sonolux render` takes `--background-image` and `--background-fit`. PNG, JPEG, WebP and JPEG XL pictures are read; edited files and a changed desktop wallpaper show up by themselves.

### Fixed

* On GNOME, `layer = "top"` could not rise above windows, because Mutter keeps desktop-type windows at the bottom. It now uses a dock window.
* The documentation said OpenGL ES 3.0 works. It does not: Sonolux needs OpenGL 3.3 core.
