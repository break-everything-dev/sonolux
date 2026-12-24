# Full-screen mode

This is the party piece: an opaque, colourful visualizer that fills a monitor, like the visualizers of the old media players, only sharper, smoother and driven by what is playing right now. Colours drift, speed follows the loudness, and every few seconds (on a beat, if it can) the scene changes.

```console
$ sonolux fullscreen
```

That opens full screen on your primary monitor, using the running daemon. `Esc` closes it again. If the daemon is not running you can still go full screen:

```console
$ sonolux fullscreen --fallback-run
```

(The application-menu entry **Sonolux Full Screen** does exactly this.) More options:

```console
$ sonolux fullscreen --output HDMI-A-1            # a specific monitor (see: sonolux list outputs)
$ sonolux fullscreen --preset galaxy              # start with a particular visualization
$ sonolux run --mode fullscreen --output all      # standalone, without a daemon
```

In full-screen mode every visualization is available, including the ones that are not desktop-ready, so you get the whole {doc}`gallery <visualizations/index>`.

## Keys and mouse

These work in full-screen and in window mode:

| Input | What it does |
|---|---|
| `Right` or `N` | Next visualization |
| `Left` | Previous visualization |
| `R` | A random visualization |
| `Space` or `P` | Pause or resume |
| `K` | Keep this visualization (the playlist stops changing it), or let it change again |
| `Up` / `Down` | More or less sensitivity (live, about 15 % per press) |
| `H` | Show the key help on screen for a few seconds |
| `F` or `F11` | Toggle between full screen and a window |
| double-click | The same, with the mouse |
| `Esc` | Close a full-screen visualizer (in a window made full screen: back to a window) |
| `Q` | Close this visualizer (or quit, if it was started with `sonolux run`) |

The keys that the control panel has too do the same there ({doc}`gui`).

The mouse pointer hides itself after two seconds without moving, and comes back when you move it. Keys follow your keyboard layout, so `F` is the key labelled F on AZERTY or Dvorak too.

When a visualization changes, its name appears briefly on screen. Turn that off with `osd = false` in `[render]`.

## A permanent full-screen instance

If you like to keep a full-screen visualizer on a second monitor, define an instance for it that does not start automatically:

```toml
[[instance]]
name = "party"
mode = "fullscreen"
output = "HDMI-A-1"
autostart = false
```

```console
$ sonolux start party        # off we go
$ sonolux stop party         # or press Esc on it
```

With `output = "all"`, one full-screen visualizer opens on every monitor.

## Movie-night and party tips

* **Sound comes from the movie.** Sonolux listens to the monitor of your default output, so whatever you play (a film, a game, a stream) drives it. See {doc}`audio` if you listen on headphones that are a different output.
* **Use a second monitor, a TV or a projector**: `sonolux fullscreen --output HDMI-A-1` while the film plays on the first one.
* **Keep it calm.** For a living-room background pick slow scenes (`aurora`, `galaxy`, `wax-lamp`, `ink`; the gallery tags every calm one) with `--preset`, or press `K` on one you like (`sonolux keep`) so it stays. Turn the sensitivity down with `Down` if it jumps around.
* **Keep it lively.** The default playlist shuffles every minute and waits for a beat before it switches. `duration_secs = 30` makes it brisker; `shuffle = false` plays your `presets` list in order.
* **Pick colours that fit the room**: `sonolux palette ember` for candlelight, `ocean` for chill, `accent` to follow your desktop's accent colour.
* **Old or modest hardware?** Use `render.fps = 30` and `render.render_scale = 0.75` to save power and fan noise, see {doc}`performance`.
* **No more than a few flashes per second.** Visualizations are designed to pulse on beats, not to strobe, but nobody has formally tested them for photosensitivity. If that matters for your audience, test first.
* **Control it from the couch.** Bind `sonolux next` to a media key or run it over SSH from your phone; see {doc}`background`.
