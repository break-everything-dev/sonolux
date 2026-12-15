# Desktop mode

Desktop mode is Sonolux's signature trick: the visualizer is a **transparent layer on your desktop**, below your windows, on every workspace, out of the taskbar and the Alt+Tab list, never taking keyboard focus, and, above all, **click-through**. Your clicks go to whatever is behind it (icons, windows, the desktop menu), exactly as if it were not there.

It is the default mode. Run `sonolux service enable` and you have it: a strip along the bottom 35 % of every monitor.

Only visualizations marked **desktop-ready** are used here, because they keep their background transparent. See the {doc}`gallery <visualizations/index>`: `bars`, `aurora`, `pulse-ring`, `wax-lamp`, `mandala` and 12 more. Others only appear if you set `allow_opaque_presets = true`, and then they paint an opaque rectangle.

## Placement

Each desktop visualizer is an **instance** described by an `[[instance]]` table in your config (see {doc}`configuration`). Without any, Sonolux behaves as if you had written:

```toml
[[instance]]
name = "desktop"
mode = "desktop"
output = "all"        # every monitor
layer = "bottom"      # above the wallpaper, below windows
anchor = "bottom"     # stuck to the bottom edge
width = "full"
height = "35%"
margin = [0, 0, 0, 0] # [top, right, bottom, left], in pixels
opacity = 1.0
click_through = true
```

The control panel can create instances for you too (*Instances* > *Add desktop instance*, see {doc}`gui`).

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

`layer` is the stacking position:

| Layer | Where it sits |
|---|---|
| `bottom` (default, recommended) | above the wallpaper, below all windows |
| `background` | with the wallpaper. On KDE Plasma it can end up *hidden behind* the wallpaper, because Plasma draws its desktop in the same layer; use `bottom` instead. |
| `top` | above normal windows, below full-screen windows. A glowing overlay on everything you do; still click-through. |
| `overlay` | above everything |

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

* On **Wayland** Plasma supports the layer-shell protocol, so Sonolux draws a proper layer surface with an empty input region. That is verified at protocol level only; transparency and click-through could not be exercised on a real Plasma session.
* On **X11** KWin needs its compositor on (the default). Sonolux uses a normal window kept *below* others, because Plasma's own desktop window would otherwise be raised over a "desktop"-type window whenever you click the desktop.
* The layer is drawn above Plasma's wallpaper, so it can visually cover desktop icons and widgets, while clicks still pass through. Real plasmashell was not part of the tests.
* "Show Desktop" and "Peek at Desktop" hide it like any other window. If that matters more to you than the plasmashell issue, try `x11_window_type = "desktop"`.

### GNOME

* GNOME's compositor (Mutter) does not implement layer-shell, so for desktop mode Sonolux runs through **XWayland** and sets desktop-window hints. This is automatic: nothing to configure, and `sonolux doctor` reports it. The consequence is that one `sonolux` process hosts all its surfaces, including full-screen ones, on XWayland.
* Make sure XWayland is available (it is by default on GNOME).
* Verified with Mutter 46 in a headless session: window placement, below-windows stacking and click-through (injected clicks passed through to a window behind). Not verified: a full GNOME Shell session, and the *Desktop Icons* (DING) extension.
* Transparency could not be checked in the test setup (no screenshot path for headless Mutter), so please report what you see.

### sway, Hyprland and other wlroots compositors

Layer-shell works as on KDE. Verified on sway (placement, stacking, click-through, hotplug). Hyprland and others use the same protocols but were not tried.

### X11 without a compositor

Transparency needs a **compositing manager**. Without one, the layer is a black box. Fix it by turning on compositing in your window manager (KWin, Mutter, Xfwm4 and Marco have their own) or by running `picom`. `sonolux doctor` warns when none is found.

## X11 window types

On X11 `x11_window_type` chooses how the layer registers with the window manager. `auto` (the default) detects the window manager and picks what works:

| Value | Meaning |
|---|---|
| `auto` | Chosen per window manager (see below). |
| `desktop` | A `DESKTOP`-type window, which is what Mutter/GNOME expects. |
| `normal-below` | A normal window kept below others (KWin, Openbox, Xfwm4 and friends). |
| `dock` | A `DOCK`-type window, like a panel. |
| `override-redirect` | An unmanaged window, for tiling window managers (i3, bspwm, awesome, dwm, ...) and setups without EWMH. |

You only need to change it if the layer appears on the wrong level or gets tiled like a normal window.

## Playing nice with games and videos

* While a full-screen application is focused, desktop layers pause (`render.pause_on_fullscreen_app`, X11) or are simply not drawn (Wayland).
* In silence the layer fades and idles ({doc}`background`).
* To keep the strip subtle, lower the `opacity`, make it shorter, or pick a calm visualization with `preset = "..."`.
