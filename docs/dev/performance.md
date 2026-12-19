# Performance: measurements and methodology

Goal (see {doc}`ARCHITECTURE`): a visualizer you can leave running all day. This page records what was measured, how, and what the numbers mean. Re-measure on a real GPU before trusting any absolute figure.

## Method

* Machine: 2 cores, **no GPU**. OpenGL is Mesa llvmpipe, so *rasterisation runs on the CPU*, in two `llvmpipe-N` worker threads inside our process. Those threads are reported separately: on a real GPU that work moves to the GPU and the process keeps only the "main" and "audio" columns.
* Session: private D-Bus, PipeWire + WirePlumber + pipewire-pulse with a null sink, headless sway (1280x720 output), release build (`lto = "thin"`, 4 codegen units). Music: `tools/gen_test_song.py` looped through `pw-play`, sampled during the musical part.
* Daemon: `sonolux daemon` with `audio.backend = "pipewire"` and one desktop instance (`anchor = "bottom"`, `height = 360`, full width, so 1280x360).
* Sampling: per-thread CPU from `/proc/<pid>/task/*/stat`, wakeups from `voluntary_ctxt_switches` deltas, memory from `smaps_rollup` and `smaps`. Each cell is the **median of 3 runs of 15-20 s**. The machine was shared with other agents, so fps (hence total CPU) varies by about 10 %; use **ms of CPU per frame**, which is stable.
* Tiny surface (64x36): approximates the CPU-side cost without rasterisation.
* Benches: `cargo run --release -p sonolux-render --example bench -- --preset bars --size 1280x360 --transparent` and `cargo run --release -p sonolux-audio --example bench`.

## Results

### Daemon, 1280x360 desktop strip

| State | CPU, whole process | of which main thread | of which llvmpipe | Wakeups/s | RSS / PSS |
|---|---|---|---|---|---|
| Silence, idle (sink suspended) | 0.1 % | 0.1 % | 0 | 4 | 127 / 120 MB |
| Silence, idle, sink kept awake by another app's silent stream | 0.6 % | 0.2 % | 0 | 191 | 125 MB |
| Paused (music playing) | 0.0 % | 0.0 % | 0 | 4 | 127 / 120 MB |
| Covered by a full-screen window (sway) | 0.25 % | 0 | 0 | 185 | 125 MB |
| Playing `bars`, scale 1.0, fps 60 (achieved 46) | 174 % (CPU saturated) | 7.9 % | 166 % | 3400 | 128 / 120 MB |
| Playing `radial`, same (achieved 43) | 175 % | 8.7 % | 166 % | 3350 | 139 / 132 MB |
| Playing `aurora` (medium), same (achieved 19) | 183 % | 4.2 % | 179 % | 1830 | 145 / 137 MB |
| `bars`, scale 0.5, fps 30 | 61 % | 5.4 % | 56 % | 2280 | 124 MB |
| `radial`, scale 0.5, fps 30 | 56 % | 5.9 % | 50 % | 2010 | 124 MB |
| `aurora`, scale 0.5, fps 30 | 94 % | 5.9 % | 87 % | 2490 | 127 MB |
| `bars`, 64x36, fps 60 | 11.8 % | 5.1 % | 6.4 % | 3000 | 116 MB |
| `aurora`, 64x36, fps 60 | 10.3 % | 4.6 % | 5.3 % | 3400 | 129 MB |

CPU per frame (all threads): bars 38 ms, radial 41 ms, aurora 96 ms at full scale; 20 / 19 / 31 ms at scale 0.5; about 2 ms at 64x36. Main-thread cost is 0.8 ms/frame at 64x36 and 1.7-2.2 ms at 1280x360, most of it the driver's flush and swap.

Audio capture threads cost about 0.4 % while music plays (PipeWire data loop plus our capture thread, about 93 wakeups/s each at the default latency).

### Other components

| Item | Result |
|---|---|
| Analyzer, 4096-point FFT, 60 ticks/s | 37 us per `update` + 13 us per tick of sample intake = about 0.3 % of one core (2048-point: 0.27 %) |
| Render bench, calling-thread CPU per frame (the real-GPU-relevant part) | 0.17-0.33 ms at 64x36; 0.75-0.9 ms at 1280x360 (still includes llvmpipe binning); about 1-5 % of a core at 60 fps |
| Render bench, 1280x360 `bars`, wall ms/frame on 2 llvmpipe threads | 14 (default bloom), 6.5 (`bloom = 0`), 4.2 (scale 0.5), 1.9 (scale 0.5, no bloom) |
| GUI idle, any page, daemon silent | 0.0 % CPU, 0-4 wakeups/s, 123-141 MB RSS (llvmpipe) |
| GUI "Now" page with the meter moving | about 10 % main thread (plus llvmpipe 55 % in software) while visible and music plays; it stops repainting when the meter settles, is minimised, or on another page |
| Startup to first mapped frame (window mode, warm cache) | bars 140-150 ms (first cold run 320 ms), aurora about 200 ms; GUI about 75 ms |
| Headless daemon (no GL): RSS / PSS | 17 / 12 MB, 5 threads |

### Software rendering on a high-DPI screen (December 2026)

Software rendering (`render.gpu = "software"`) on high-DPI screens was far too expensive: every physical pixel of every frame, plus bloom from half that resolution. Measured on headless sway (pixman) with a 3840x2160 output at scale 2, the real daemon, synthetic audio, a release build, on a 2-core machine, with one desktop instance filling the screen. CPU per frame is the process's CPU time (all threads) divided by frames drawn; the frame rate is CPU-bound here, so per-frame cost is the stable figure. Runs vary by about 10 %.

| Instance, 3840x2160 at scale 2 | Before | `hidpi = "full"` (bloom capped at 540 lines, texelFetch) | Default now (logical-size buffers, software bloom) |
|---|---|---|---|
| `bars`, desktop layer | 864-870 ms | 494 ms | 142-156 ms |
| `edge-glow`, overlay | 1025-1134 ms | 718 ms | 185 ms |

Stage times at a logical size of about 1.5 Mpx, with `glFinish` between stages: preset passes 22 ms wall (2 threads), bloom 45 ms before the software pyramid and about 18 ms after, composite 23 ms before texelFetch and about 16 ms after. Float-texture sampling dominates llvmpipe's cost: the composite's single `texture()` read of the RGBA16F scene cost as much as the rest of the shader, so at `render_scale = 1` it reads with `texelFetch`. Generating both dither values from one hash saved nothing measurable and was not kept. At 1920x1080 (scale 1) `bars` went from 200 to 166 ms per frame: only the software bloom applies there.

Reproduce with `tools/measure-cpu.sh bars` (or `LAYER=overlay tools/measure-cpu.sh edge-glow`); extra arguments are `[render]` lines, such as `'hidpi = "full"'`, and `SONOLUX=path/to/sonolux` measures another build.

### Memory: what dominates

Of about 125 MB idle RSS, the daemon's own Rust allocations are about 4 MB anonymous plus about 8 MB of binary pages (a headless daemon with PipeWire capture has 17 MB RSS). The rest is the software GL driver: `libLLVM` (54 MB resident, the shader JIT), Mesa `[heap]` (34-43 MB: render targets, JIT state) and `libgallium` (11 MB). Cycling through all 14 desktop-ready presets grows RSS from 138 MB to 176 MB (llvmpipe compiles and keeps each preset's shaders, about 3 MB each) and then stays flat on later cycles, so there is no leak. `malloc_trim` returned only 2 MB. The 60 MB / 80 MB budget in `ARCHITECTURE.md` cannot be checked here; with a hardware driver the JIT (about 55 MB) disappears and textures live in video memory, so about 30-50 MB is expected, but this is not measured.

### Expected behaviour on a real GPU

The `llvmpipe` column goes to the GPU. Remaining CPU is roughly main thread (about 0.2-0.8 ms/frame of command submission, so 1-5 % at 60 fps) plus audio (0.4 %) plus analysis (0.3 %). Idle and paused costs are as measured, since they involve no GL work. GPU load scales with pixels: bloom is about half the frame at 1280x360 in software (see the bench), so `bloom = 0` and `render_scale` are the dials.

## Behaviour checks

* Idle (silence) and paused: the main thread only wakes at `idle_poll_hz` (4/s). Pause stops audio capture entirely (0 audio wakeups).
* A desktop layer covered by a full-screen window stops drawing (0 fps, sway). Audio capture keeps running (0.25 %, 185 wakeups/s) because nothing tells the app that it is hidden.
* No thread spins. The GUI does not repaint while nothing changes.
* Steady-state rendering makes no Rust heap allocations (`steady_state_rendering_does_not_allocate`). A `strace -c` of the main loop at 60 fps shows about 10 syscalls per frame; the thousands of futex calls are llvmpipe's own thread hand-off.

## Binary size and build profile

Built with `CARGO_PROFILE_RELEASE_*` overrides, same source:

| Profile | `sonolux` | `sonolux-gui` | Build time (2 cores, both binaries) |
|---|---|---|---|
| Current (thin LTO, 4 cgu, unwind) | 18.9 MB | 14.4 MB | about 4 min |
| `lto = "fat"`, `codegen-units = 1` | 15.4 MB | 11.6 MB | 6.6 min |
| plus `panic = "abort"` | 13.6 MB | 10.4 MB | 7.1 min |
| plus `opt-level = "s"` | 11.4 MB | 8.9 MB | 4.4 min |
| Current, `strip --strip-all` | 14.6 MB | 11.3 MB | - |

Runtime was not compared between profiles: nearly all per-frame work is in the GL driver, and our own code is about 0.3 % analysis plus about 1 ms/frame submission, so differences would be below the noise on this shared machine. Binary pages touched at run time are only about 8 MB, so size does not translate into RSS. `panic = "abort"` would make a panic in any thread (for example the IPC thread) kill the daemon, so it is not recommended. Fat LTO and `strip = "symbols"` are free for users but cost build time and backtrace names. Not applied; a packaging decision.

## Findings and proposals

1. **Audio quantum.** PipeWire rounds the requested `node.latency` down to a power of two. The default `latency_ms = 15` asks for 720 samples and gets **512 (10.7 ms)**. That also drops the sink's graph quantum from 2048 (a lazy player) to 512, i.e. it quadruples the audio graph's wakeups for the whole system while we run. Measured on a headless daemon: `latency_ms` 15 gives 93 wakeups/s per audio thread (217/s total), 22 gives 47 (124/s), 43 gives 23 (77/s). Proposal: default to 22 (1024 samples, 21 ms). The cost is that new samples arrive at 47 Hz, below a 60 fps display, so some frames see unchanged audio; the analyzer smoothing hides most of it but I did not judge it by eye. Users can already set it.
2. **Default fps.** Recommend 30 fps for desktop-layer instances and 60 for full screen and windows. A thin background strip is peripheral, and halving fps halves the GPU or CPU cost; full-screen is the foreground experience where motion smoothness is the point. Not applied because it is a visible change; it is a one-line default (`render.fps` is global today, so it needs a per-mode default).
3. **Bloom** is half of the frame cost in software. A quarter-resolution first bloom level would cut it, at a small look change.
4. **Idle with a running sink** costs 0.6 % and 190 wakeups/s, and a covered desktop costs 0.25 %, because capture never stops. Possible fix: raise the stream's quantum while all instances are idle or have received no frame callback for a few seconds.
5. Software rendering users can cap the rasteriser threads with `LP_NUM_THREADS=1` (a Mesa setting, not tested here).

No code change was clearly safe and worthwhile, so none was made.
