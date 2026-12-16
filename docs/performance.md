# Performance tuning

A visualizer should never make your computer feel slow. Sonolux is built to be thrifty, and when it is not thrifty enough there are four dials. This page also says plainly what has and has not been measured.

## What it costs, honestly

* **Silent or paused: close to nothing.** When the music stops, Sonolux fades out and stops drawing; it only wakes a few times a second to check whether sound is back. A paused instance draws nothing at all. On sway the idle daemon used about one CPU tick in ten seconds.
* **Playing: it depends on your GPU, your screen and the visualization.** Every visualization is a set of GLSL shaders, and the `cost` label (low, medium, high) in the {doc}`gallery <visualizations/index>` says how demanding each one is.
* **What was not measured.** All development testing ran on a machine **without a GPU**, using Mesa's software renderer (llvmpipe), which is far slower than any real graphics card. We therefore have no frame-time or power numbers from real hardware yet, and the memory figure we saw (about 125 MB) is dominated by the software renderer (about 105 MB of it); without OpenGL the daemon itself uses about 17 MB. It is not representative of GPU drivers. If you measure it on your system, we would love to know.

(keep-it-off-the-gpu)=
## Keep it off the GPU

By default Sonolux does not choose a graphics card. On screen it draws through your compositor's (Wayland) or X server's connection, so the OpenGL driver uses the GPU your desktop runs on. That includes choices you made for all programs, such as `DRI_PRIME=1` or NVIDIA's PRIME offload variables. This is `gpu = "auto"`.

If you would rather keep the GPU free for a game or other programs, draw on the CPU instead:

```toml
[render]
gpu = "software"
```

This uses Mesa's llvmpipe, so it costs CPU time. Pair it with `desktop_fps = 30` (or lower) and a smaller `render_scale`. Mesa must be installed (Debian and Ubuntu: `libegl-mesa0` and `libgl1-mesa-dri`; Fedora: `mesa-dri-drivers` and `mesa-libEGL`; Arch: `mesa`). If no CPU renderer is available, Sonolux refuses to draw rather than quietly use the GPU: the instance shows `no output`, and `sonolux status` says why.

You can set it in three ways:

* the config file, as above;
* `--gpu auto|software` on any command (or `SONOLUX_GPU`), which wins over the config file, also after `sonolux reload`;
* the control panel: Settings, Performance, *Use the graphics card* (on is `auto`, off is `software`).

A change applies at once. The running visualizer restarts itself in place and keeps its instances, visualization, palette, parameters, opacity and pause state. Control commands sent meanwhile wait a moment for their answer. Unlike `fps` and `vsync`, you do not need to restart anything by hand.

The setting covers the visualizer (`sonolux run`, `daemon` and `fullscreen`), the control panel's own window, `sonolux render` (including `--thumbnails`) and what `sonolux doctor` checks.

**Headless commands.** On-screen modes follow the compositor. `sonolux render`, thumbnails and the doctor's render check draw with nothing on screen, so there is no compositor to follow. They use the driver's default device (Mesa's surfaceless platform, or else the first EGL device), and still honour `gpu`. (`sonolux daemon --headless` is a test mode with no graphics at all.)

With `auto`, you do not have to do anything if the GPU fails: see {ref}`the fall-back <gpu-fallback>` in the troubleshooting page.

## The four dials

All are in the `[render]` section of {doc}`your config <configuration>` and take effect after `sonolux reload` (`fps` and `vsync` need a restart; `sonolux reload` says so).

### 1. `fps`: how often it draws

Desktop layers are capped at `desktop_fps` (default 30), and windows and full screen at `fps` (default 60). Halving the rate halves the GPU work, and most visualizations still look smooth:

```toml
[render]
desktop_fps = 30   # the layer behind your windows
fps = 30           # windows and full screen
```

Both are caps: the visualizer does not draw faster than this. With `vsync = true` (the default) frames are also paced to your display.

### 2. `render_scale`: how many pixels it draws

The visualizer renders at a fraction of the surface's resolution and scales the result up. Glowing, soft visuals hide this well:

```toml
[render]
render_scale = 0.5      # a quarter of the pixels
```

Range 0.1 to 2.0. Try 0.75 first. Values above 1 render more pixels than the screen has, which only makes sense on a very fast GPU.

### 3. Idle: how fast it falls asleep

```toml
[render]
silence_timeout = 10.0   # seconds of silence before fading out and idling (0 = never)
idle_poll_hz = 4.0       # how often to check for sound while idle
```

Lower `silence_timeout` if you want the desktop to go quiet sooner. Raising `idle_poll_hz` makes it wake faster at a tiny cost.

### 4. Choose lighter visualizations

* **Smaller layer.** A desktop strip of `height = "20%"` has a fraction of the pixels of a full screen. See {doc}`desktop-mode`.
* **Pick by cost.** The 14 *low*-cost visualizations that are also desktop-ready are `bars`, `circle`, `graph`, `pulse-ring`, `hyperspace`, `wax-lamp`, `mandala`, `mirror-bars`, `phosphor`, `polygon-shards`, `radial`, `ridgeline`, `waterfall` and `wave`:

  ```toml
  [playlist]
  presets = ["bars", "pulse-ring", "mandala", "wax-lamp", "wave"]
  ```

* **Exclude the heavy ones.** The most demanding are the `high` ones, mostly simulations and ray marching. Keep them out of your rotation on modest hardware:

  ```toml
  [playlist]
  exclude = ["ferrofluid", "ink", "liquid-chrome", "reaction-diffusion", "ripples", "synthwave-horizon"]
  ```


## Other things that help

* **Pause when you are busy.** `sonolux pause` (bind it to a key, see {doc}`background`) draws nothing at all. On X11, `pause_on_fullscreen_app = true` (the default) pauses desktop layers whenever a full-screen game or video is focused.
* **Latency.** `audio.latency_ms` is 22 by default, which PipeWire turns into a 1024-sample period (about 47 wakeups a second per audio thread). A lower value such as 15 is rounded down to a 512-sample period, which doubles the wakeups and makes the whole audio system wake more often; `43` halves them again, at the price of a slightly steppier display.
* **Post-processing.** Bloom, grain and chromatic aberration are extra work on every frame. `bloom = 0` in `[render.post]` removes the glow.
* **Many monitors, many layers.** Each monitor with a layer is another surface to draw. Restrict an instance to one monitor with `output = "DP-1"`.
* **Software rendering?** If `sonolux doctor` says `llvmpipe`, you have no GPU driver for OpenGL: install your GPU's Mesa or proprietary driver. If you want it on purpose, see {ref}`keep-it-off-the-gpu`. Until then use `fps = 20`, `render_scale = 0.4` and the low-cost visualizations.

## Check what it is doing

```console
$ sonolux status          # the FPS column is the measured frame rate
$ top -p $(pgrep -x sonolux)
```
