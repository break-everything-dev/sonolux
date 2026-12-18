# Desktop mode

Desktop mode is Sonolux's signature trick: the visualizer is a **transparent layer on your desktop**, on top of your windows (or, if you prefer, behind them), on every workspace, out of the taskbar and the Alt+Tab list, never taking keyboard focus, and, above all, **click-through**. Your clicks go to whatever is behind it (icons, windows, the desktop menu), exactly as if it were not there.

You have two simple choices for where it sits:

* **On top** (the default, `layer = "top"`). Above your normal windows, transparent and click-through, so your clicks go to the window under it. It steps aside for full-screen apps such as video and games: they cover it, and it stops drawing meanwhile.
* **On the desktop** (`layer = "desktop"`). Like a desktop widget: above the wallpaper, behind every window.

It is the default mode. Run `sonolux service enable` and you have it: a strip along the bottom 35 % of every monitor.

Only visualizations marked **desktop-ready** are used here, because they keep their background transparent. See the {doc}`gallery <visualizations/index>`: `bars`, `aurora`, `pulse-ring`, `wax-lamp`, `mandala` and 12 more. Others only appear if you set `allow_opaque_presets = true`, and then they paint an opaque rectangle.

## Placement

Each desktop visualizer is an **instance** described by an `[[instance]]` table in your config (see {doc}`configuration`). Without any, Sonolux behaves as if you had written:

```toml
[[instance]]
name = "desktop"
mode = "desktop"
output = "all"        # every monitor
layer = "top"         # on top of your windows (click-through)
anchor = "bottom"     # stuck to the bottom edge
width = "full"
height = "35%"
margin = [0, 0, 0, 0] # [top, right, bottom, left], in pixels
opacity = 1.0
click_through = true
```

The control panel can create instances for you too (*Instances* > *Add desktop instance*, see {doc}`gui`).

### On top or on the desktop

Pick one in the config, with `layer` in an `[[instance]]` table:

```toml
[[instance]]
name = "desktop"
layer = "desktop"     # behind your windows; "top" (the default) puts it on top
```

Or switch while Sonolux runs:

```console
$ sonolux layer desktop           # every desktop visualizer, at once
$ sonolux layer top -i corner     # only the instance called "corner"
$ sonolux layer                   # show where each one is
```

The visualizer moves in the same process and keeps its visualization. The choice lasts until that visualizer stops, and survives `sonolux reload`. To keep it for good, set `layer` in the config. The control panel does that for you: each running desktop visualizer has a *Position* row on the Instances page with an *On top* and an *On the desktop* chip, and a click applies the choice at once and saves it for instances from the config file (see {doc}`gui`). You can also start with a choice: `sonolux run --layer desktop`.

Window and full-screen instances cannot be moved. They stack like any window.

### Anchor, width and height

`anchor` says where the layer sits on the monitor:

| Anchor | Result | `width` / `height` |
|---|---|---|
| `fill` | the whole monitor | both ignored |
| `top`, `bottom` | a full-width band on that edge | `height` applies; `width` is ignored |
| `left`, `right` | a full-height band on that edge | `width` applies; `height` is ignored |
| `center` | centred on the monitor | both apply |
| `top-left`, `top-right`, `bottom-left`, `bottom-right` | a box in that corner | both apply |

Sizes are written as pixels (`300` or `"300px"`), a percentage of the monitor (`"35%"`), or `"full"`. `margin = [top, right, bottom, left]` leaves a gap, but only on the edges the layer is anchored to. For example a floating box in the top-right corner:

```toml
[[instance]]
name = "corner"
anchor = "top-right"
width = "25%"
height = "25%"
margin = [24, 24, 0, 0]
opacity = 0.9
preset = "pulse-ring"      # pin one visualization instead of following the playlist
```

### Layers

`layer` is the stacking position. The two everyday choices come first:

| Layer | Where it sits |
|---|---|
| `top` (default) | **On top.** Above normal windows, below full-screen windows. A glowing overlay on everything you do; still click-through, on every workspace, never takes focus. It stops drawing while a full-screen app covers it. |
| `bottom` | **On the desktop.** Above the wallpaper, behind every window, like a desktop widget. `desktop` means the same. |
| `overlay` | Above everything, even full-screen video and games (on Wayland; X11 window managers have no layer above full-screen windows and treat it like `top`). It does not pause for full-screen apps, and it ignores the space panels reserve, so it reaches the screen edges and covers the taskbar: a full-screen film hides the taskbar anyway. |
| `background` | With the wallpaper. On KDE Plasma it can end up *hidden behind* the wallpaper, because Plasma draws its desktop in the same layer; use `desktop` instead. |

Plain-word names are accepted in the config and on the command line: `desktop`, `below` and `behind` mean `bottom`; `above` and `on-top` mean `top`; `wallpaper` means `background`.

### Opacity

`opacity` goes from 0 (invisible) to 1. Change it live, no restart:

```console
$ sonolux opacity 0.4
$ sonolux opacity 0.8 -i corner     # only the instance called "corner"
```

### Light wallpapers: the dark halo

Most visualizations are made of light, which looks best on a dark background and washes out on a light wallpaper. Set `backdrop` (0 to 1, default 0 = off) on the instance to draw a soft dark halo behind the content:

```toml
[[instance]]
name = "desktop"
backdrop = 0.6
```

Only the shapes get a shadow; the rest of the strip stays fully transparent, and clicks still pass through. The control panel has a "Dark halo" slider on the Instances page (and in the add-instance dialog); `sonolux reload` applies a change to the config file. The cost is small (a few blurs of a 160-pixel-high image). Try it offline with `sonolux render --preset aurora --transparent --backdrop 0.6 --out a.png`.

### A picture under the visuals

Give a visualizer a picture to draw on: your own photo, or your desktop's wallpaper. Together with *on the desktop* this turns Sonolux into a living wallpaper, and it works on windows and full screen too.

```console
$ sonolux background ~/Pictures/mountains.jpg     # a picture of your own
$ sonolux background wallpaper                    # your desktop's wallpaper
$ sonolux background --fit contain                # show the whole picture
$ sonolux background none
```

Or in the config file:

```toml
[[instance]]
name = "desktop"
anchor = "fill"
layer = "desktop"
background_image = "wallpaper"
background_fit = "cover"
```

Sonolux reads PNG, JPEG, WebP and JPEG XL pictures, scales very large ones down to 4096 pixels, and keeps one copy in memory however many screens show it. `wallpaper` asks Plasma (its desktop configuration) or GNOME (`org.gnome.desktop.background`, the dark variant when you prefer dark) which picture is in use, including wallpaper packages and GNOME's day/night slide shows, and notices when you change it. Edit a picture file and the new version shows within about ten seconds.

The fits are those of a wallpaper: **cover** fills the visualizer and crops the edges (the default), **contain** shows the whole picture with black bars, **stretch** fills it ignoring the proportions, and **center** shows it at its actual size. The picture follows `opacity`, but not the fade-out over silence: when the music stops, the visuals fade away and the picture stays. The dark halo (`backdrop`) also works over a picture.

`sonolux background` changes the running visualizer at once, and saves the picture in the config file for instances defined there; visualizers started on the fly keep it until they stop. `sonolux background` with no value shows each one's picture, and `sonolux status --json` has `background` and, when the picture cannot be read, `background_error`. Try one offline with `sonolux render --preset aurora --background-image ~/Pictures/mountains.jpg --out a.png`.

The control panel has a **Picture** row on the Instances page: *None*, *My wallpaper*, or *Choose…*, which opens your desktop's file chooser.

### Click-through

`click_through = true` (the default) makes the layer completely transparent to the mouse. Sonolux does this by giving the surface an **empty input region**, the same way on every platform, and it re-applies it when a window manager rebuilds its window frames. The development team checked it by injecting real clicks on several X11 window managers, sway and GNOME's Mutter; see {doc}`compatibility` for exactly what was tried and what was not.

Setting it to `false` makes the layer catch mouse clicks, which is only useful for debugging. The visualizer never takes keyboard focus either way.

## Several instances and several monitors

`output` picks the monitor: `"all"` (the default; one layer per monitor), `"primary"`, or a connector name from `sonolux list outputs` such as `"DP-1"`. You can have as many instances as you like:

```toml
# A band along the bottom of the main monitor...
[[instance]]
name = "main"
output = "DP-1"
preset = "bars"

# ...and a calm aurora filling the second one.
[[instance]]
name = "side"
output = "HDMI-A-1"
anchor = "fill"
preset = "aurora"
opacity = 0.7
```

```console
$ sonolux next -i main        # only changes the first one
$ sonolux stop side           # close the second
$ sonolux start side          # and bring it back
```

Monitors can be plugged and unplugged while Sonolux runs: layers on a removed monitor are closed and come back with it. On Wayland this was verified on sway. On X11 only unit tests and start-up exercise the code, so treat X11 hotplug as unproven.

## KDE Plasma and GNOME notes

### KDE Plasma

To make Sonolux the wallpaper itself (behind your desktop icons and widgets, chosen in Plasma's wallpaper settings), see {doc}`plasma-wallpaper`.

* On **Wayland** Plasma supports the layer-shell protocol, so Sonolux draws a proper layer surface with an empty input region. Click-through, stacking and full-screen behaviour were checked on KWin 5.27 and 6.6 run nested in a test display, not on a real Plasma session.
* **"Show Desktop" (Meta+D) on Plasma 6 Wayland** leaves Sonolux on screen, on either layer, and **Dim Inactive** leaves it undimmed. KWin treats a layer surface as an ordinary window unless its name says otherwise, and Plasma 6 hides and dims ordinary windows. So on KWin 6 Sonolux names its surfaces after what they are: `desktop` on the desktop layer, like Plasma's desktop, and `dock` on top, like its panels. Stacking still follows `layer`, and no screen space is reserved.
* **Switching virtual desktops on Plasma 6**: on the desktop layer, Sonolux slides with the wallpaper and stays under the windows sliding in. On top it stays put above them. On **Plasma 5** Wayland, Show Desktop raises Plasma's desktop over a visualizer on the desktop layer until it ends (`sonolux doctor` says so); `top` stays visible.
* On **X11** KWin needs its compositor on (the default). Sonolux uses a normal window kept *below* others, because Plasma's own desktop window would otherwise be raised over a "desktop"-type window whenever you click the desktop.
* The layer is drawn above Plasma's wallpaper, so it can visually cover desktop icons and widgets, while clicks still pass through. Real plasmashell was not part of the tests.
* On **X11**, "Show Desktop" and "Peek at Desktop" hide it like any other window. If that matters more to you than the plasmashell issue, try `x11_window_type = "desktop"`.

### GNOME

* GNOME's compositor (Mutter) does not implement layer-shell, so for desktop mode Sonolux runs through **XWayland** and sets desktop-window hints. This is automatic: nothing to configure, and `sonolux doctor` reports it. The consequence is that one `sonolux` process hosts all its surfaces, including full-screen ones, on XWayland.
* Make sure XWayland is available (it is by default on GNOME).
* Mutter always keeps "desktop"-type windows at the very bottom, so "on top" uses a **dock-type window** (`_NET_WM_WINDOW_TYPE_DOCK` with `_NET_WM_STATE_ABOVE`). Mutter keeps it above normal windows and drops it below full-screen ones. "On the desktop" keeps the desktop-type window.
* Verified with Mutter 46 in a headless session: window placement, click-through (injected clicks passed through to a window behind), "on top" above a window, and switching with `sonolux layer desktop` and `sonolux layer top` while running. Not verified: a full GNOME Shell session, and the *Desktop Icons* (DING) extension.
* Transparency could not be checked in the test setup (no screenshot path for headless Mutter), so please report what you see.

### sway, Hyprland and other wlroots compositors

Layer-shell works as on KDE. Verified on sway (placement, stacking, click-through, hotplug). Hyprland and others use the same protocols but were not tried.

### X11 without a compositor

Transparency needs a **compositing manager**. Without one, the layer is a black box. Fix it by turning on compositing in your window manager (KWin, Mutter, Xfwm4 and Marco have their own) or by running `picom`. `sonolux doctor` warns when none is found.

## X11 window types

On X11 `x11_window_type` chooses how the layer registers with the window manager. `auto` (the default) detects the window manager and your `layer`, and picks what works:

| Value | Meaning |
|---|---|
| `auto` | Chosen per window manager (see below). |
| `desktop` | A `DESKTOP`-type window, which sits at the very bottom on Mutter/GNOME. |
| `normal-below` | A normal window kept below others (KWin, Openbox, Xfwm4 and friends). |
| `dock` | A `DOCK`-type window, like a panel. On Mutter, `auto` picks this for "on top". |
| `override-redirect` | An unmanaged window, for tiling window managers (i3, bspwm, awesome, dwm, ...) and setups without EWMH. |

You only need to change it if the layer appears on the wrong level or gets tiled like a normal window.

## Playing nice with games and videos

* On top of your windows, it keeps clear of panels and docks (`overlay` covers them on purpose): layer-shell compositors place it beside them, and on X11 it stays inside the work area the window manager publishes (`_NET_WORKAREA`). With several monitors, X11 has only one work area for all of them, so a panel on one monitor can leave a gap of the same size on the others.
* With a tiling window manager or none (an override-redirect window, which nothing stacks), Sonolux raises it again whenever another window appears or is restacked.
* On GNOME with Ubuntu Dock (Dash to Dock) set to hide automatically, the dock may stay hidden while the visualizer overlaps it, since GNOME counts it as a window in the way. Move it with `anchor`, make it smaller, or put it on the desktop.
* "On top" steps aside for full-screen apps: they cover it. On X11, desktop layers pause while a full-screen application is focused (`render.pause_on_fullscreen_app`). On Wayland they are simply not drawn (0 fps). Use `layer = "overlay"` if you want it above full-screen apps too.
* In silence the layer fades and idles ({doc}`background`).
* To keep the strip subtle, lower the `opacity`, make it shorter, or pick a calm visualization with `preset = "..."`.

### Round the edges while you watch

Four visualizations draw only round the edges of the screen and leave the middle clear, so they can run during a film or a game without pulling your eyes away. All four put the bass along the bottom and the treble along the top, and let each side follow its own speaker:

| Visualization | What it does |
|---|---|
| {ref}`preset-edge-glow` | A soft light falling in from the edges; loud scenes brighten and colour it, quiet ones leave a faint glow. The calmest. |
| {ref}`preset-edge-current` | A thin wire with sparks running round it: they crawl in quiet scenes and race when the music picks up, and beats send a surge round the frame. |
| {ref}`preset-edge-bars` | Small spectrum bars standing on all four edges, pointing inwards. |
| {ref}`preset-edge-string` | A fine line that is a plain rectangle when it is quiet; the sound shakes it and beats pluck it, and the waves run round the frame like on a string. |

Give one the whole screen, above full-screen video, and keep it (here Edge Glow; use `edge-current`, `edge-bars` or `edge-string` for the others):

```toml
[[instance]]
name = "edges"
mode = "desktop"
anchor = "fill"
layer = "overlay"      # above full-screen video and games
preset = "edge-glow"   # keep it: no playlist rotation
```

In the control panel, on the Instances page, edit the instance (the pencil): place it on the *Whole screen* and set its layer to *Above everything* (or use the **Position** row's chip); then pick the visualization and pin it. Above everything, it reaches the very edges of the screen, over the taskbar. Each has its own settings on the Tune page: Edge Glow's **Calm** decides how slowly the light follows the sound and **Depth** how far it reaches in; Edge Current's **Speed**, Edge String's **Swing** and Edge Bars' **Length** do the same jobs for the others. Mind that `overlay` needs Wayland: X11 window managers keep full-screen windows above everything, so there it works with a maximised (not full-screen) player. A full-screen surface on top also keeps the compositor from handing the video straight to the display, which costs a little power; lower `fps` if that matters.
