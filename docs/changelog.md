# Changelog

All notable changes to Sonolux are recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project aims to follow [Semantic Versioning](https://semver.org/) once it reaches 1.0.

## Unreleased

### Changed

* Desktop visualizers now sit on top of your windows by default (`layer = "top"`): transparent, click-through, and stepping aside for full-screen apps. Set `layer = "desktop"` for the old behaviour, behind your windows. This also applies to instances that earlier versions of the control panel saved without a `layer` key (it left out values equal to the old default).

### Added

* Three more visualizations round the edges of the screen, for films and games, joining Edge Glow: **Edge Current** (sparks running along a wire, crawling in quiet scenes and racing in loud ones; beats send a surge), **Edge Bars** (small spectrum bars on all four edges) and **Edge String** (a plain rectangle at rest that the sound shakes and beats pluck, with the waves running round the frame). All four share the same layout: bass along the bottom, treble along the top, each side from its own speaker. Shaders can use it too: `#include "edge.glsl"`.
* Edit a running desktop instance in the control panel: a pencil on its card opens the add form filled in with its settings, and **Save** changes it in place, without stopping it (only a new position, size or layer redraws it), and in the config file. Before, a change meant removing the instance and adding it again. For scripts, the daemon takes the new `update_instance` request, and `status` now reports each desktop instance's settings (`config`).
* **Edge Glow**, a new visualization for films and games: a soft light round the edges of the screen that leaves the middle clear. Bass glows along the bottom, treble along the top, and each side follows its own speaker, so a sound moving between them moves the light. See "A glow round the screen while you watch" in the desktop-mode docs.
* **Stereo for visualizations.** The analyzer now reports left and right loudness, where the sound sits between the speakers (`uBalance`) and how wide the mix is (`uWidth`), and shaders get `bandL`, `bandR` and `balanceAt`. Bars has a **Stereo** option (left speaker on the left half), Hyperspace turns towards the speaker the sound comes from, and Ripples drops its stones and rain nearer it ("Follow the sound" in both; 0 turns it off).
* Keep a visualization: `sonolux keep` (and `keep --off`), `sonolux set ID --keep`, a pin on the control panel's *Now playing* page, and `K` in full-screen and window views. A kept instance is left alone by the playlist; switching by hand while kept keeps the new one. Instances from the config file remember it there (`preset`), and `sonolux status` marks them `(kept)`.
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
* The Sonolux wallpaper for KDE Plasma 6: `sonolux wallpaper install`, then pick "Sonolux" in Plasma's wallpaper settings, with a visualization or the playlist, colours, a picture with its fit, the dark halo and a lower rendering resolution for each screen. The daemon draws it without a window, on a thread of its own, and sends it to Plasma through PipeWire. It starts Sonolux when needed (the service, if you enabled it), draws nothing while nobody watches or while the music is silent, survives restarts of the daemon and of PipeWire, and stops the stream when Plasma lets go of it. `tools/install.sh` installs the wallpaper too.
* `mode = "stream"` instances: a visualizer without a window, sent as a PipeWire video stream (RGBA, at `render.desktop_fps`). `sonolux wallpaper open` and `close` start and stop them; the reply names the node and its `object.serial`.
* `sonolux daemon --no-instances` starts the daemon without the visualizers of the config file.
* A picture under the visuals keeps the rotation to see-through visualizations, and visualizations leave their own backdrop out over it.
* Background pictures: `background_image` (an image file, or `"wallpaper"` for your desktop's wallpaper on Plasma and GNOME) and `background_fit` (`cover`, `contain`, `stretch`, `center`) draw a picture under the visuals, in every mode. `sonolux background` changes it while Sonolux runs (and saves it for configured instances), the control panel has a *Picture* row with a file chooser, and `sonolux render` takes `--background-image` and `--background-fit`. PNG, JPEG, WebP and JPEG XL pictures are read; edited files and a changed desktop wallpaper show up by themselves.

### Fixed

* Sonolux could be skipped at login for the whole session. The systemd service only started if systemd already knew the display (`WAYLAND_DISPLAY` / `DISPLAY`) when the session reached `graphical-session.target`, and some sessions reach it first, for instance when another user service wants it early. The service now starts the daemon with `--wait-for-display`: without a display, it waits until the desktop tells systemd one, then starts, with no CPU used meanwhile and the reason shown in `systemctl --user status sonolux`. `sonolux start` and `sonolux doctor` explain a waiting or skipped service, and `doctor` flags a service from an older Sonolux; `tools/install.sh` updates the one you enabled, otherwise run `sonolux service install` once.
* *Above everything* (the overlay layer) was only offered when adding an instance, so a visualizer switched to Edge Glow stayed *On top* and disappeared behind full-screen video. It is now in every instance's **Position** row. On that layer a visualizer also ignores the space panels reserve and reaches the screen edges, over the taskbar; before, it stopped above the taskbar even over a full-screen film.
* On KDE Plasma 6 Wayland with the Slide effect (the default), a visualizer on the desktop layer jumped above the windows for a moment at every switch between virtual desktops, then dropped back. KWin draws dock-type surfaces above all windows while it slides, so on KWin 6 surfaces under the windows are now desktop-type: they slide with the wallpaper and stay under the windows. Surfaces on top keep the dock type ([#9](https://github.com/break-everything-dev/sonolux/issues/9)).
* The KDE Plasma wallpaper showed its frame shifted sideways, wrapping round at the edge, on Plasma 6 with a recent PipeWire. KDE's PipeWire module reads a shared-memory frame from the start of its file and ignores where PipeWire put it inside. Sonolux now allocates the stream's buffers itself, one file each with the frame at the start. It also no longer offers in-process (MemPtr) buffers, which crash KPipeWire before 6.7.
* On KDE Plasma 6 Wayland, "Show Desktop" (Meta+D) hid desktop visualizers until another window was opened. On KWin 6 they now name their layer surfaces `dock`, as Plasma's panels do, so Show Desktop leaves them on screen; stacking still follows `layer`. On Plasma 5, `sonolux doctor` notes that Show Desktop covers the desktop layer.
* Building with clang 22 or newer failed in the `libspa` crate ("no field `data` on type `spa_pod_builder`"). Sonolux now uses pipewire-rs 0.10, whose bindings are generated with a bindgen that handles the newer clang ([#1](https://github.com/break-everything-dev/sonolux/issues/1)).
* `tools/install.sh` checks for Rust and the development libraries before it starts building, and names the packages to install for Debian/Ubuntu, Fedora, Arch and openSUSE; `--check` runs only this check. Before, a missing package showed up after every crate had been downloaded.
* On GNOME, `layer = "top"` could not rise above windows, because Mutter keeps desktop-type windows at the bottom. It now uses a dock window.
* The documentation said OpenGL ES 3.0 works. It does not: Sonolux needs OpenGL 3.3 core.
