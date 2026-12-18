# Sonolux as your KDE Plasma wallpaper

On KDE Plasma 6 Sonolux can be your wallpaper. Plasma lists it next to its own wallpaper types, and it stays behind your desktop icons and widgets like any other wallpaper. Set it for each screen, and optionally put a picture under the visuals.

This differs from a desktop visualizer *on the desktop* (`layer = "desktop"`, see {doc}`desktop-mode`), which is a transparent window that sits above the wallpaper. As the wallpaper, Sonolux *is* the background: Plasma draws it, so it is covered by your desktop icons and widgets.

## Install it

```console
$ sonolux wallpaper install
Installed the Sonolux wallpaper for KDE Plasma 6 in ~/.local/share/plasma/wallpapers/io.github.break_everything_dev.sonolux.
Right-click the desktop, choose "Desktop and Wallpaper", and pick "Sonolux".
```

`tools/install.sh` installs it too, into `share/plasma/wallpapers/` of its prefix. `sonolux wallpaper uninstall` removes the copy from your home folder. Pick another wallpaper type in Plasma's settings first.

The wallpaper needs:

* **KDE Plasma 6.** (Plasma 5 is not supported.)
* **PipeWire**, which Plasma 6 uses anyway.
* **KDE's PipeWire module for QML (KPipeWire).** It comes with Plasma, and Plasma's own task manager previews use it. If it is missing, the wallpaper shows only the picture and says why in a corner. Look for `kpipewire` or `qml6-module-org-kde-pipewire` in your distribution.

You do not need to start Sonolux yourself. If the Sonolux daemon is not running, the wallpaper starts it. If you enabled the service (`sonolux service enable`), it starts that, so your other visualizers come up as at login. Otherwise it runs `sonolux daemon --no-instances`, which leaves the visualizers in your config file alone: no strip appears on top of your windows unless you asked for one.

## Settings

Right-click the desktop, choose **Desktop and Wallpaper**, and pick **Sonolux**:

| Setting | What it does |
|---|---|
| Visualization | One visualization, or *Rotate through the playlist* (the default). Visualizations marked "(covers the picture)" paint their own background. |
| Colours | Each visualization's own palette, colours that change with the music, your accent colour, or any of the 20 palettes. |
| Picture | A picture under the visuals (PNG, JPEG, WebP or JPEG XL), or none (black). While a picture is set, the rotation keeps to see-through visualizations. |
| Fit | How the picture fills the screen: *Fill* (crop the edges), *Whole picture* (with black bars), *Stretch* or *Center* (actual size). |
| Dark halo | A soft shadow behind the visuals, so they stay readable on a light picture. |
| Resolution | *Full*, *Three quarters* or *Half*. Plasma scales the frames up to the screen. Lower is much lighter on the computer (see below). |

Every screen has its own settings and its own visualizer, named `wallpaper-<screen>` (for example `wallpaper-DP-1`). The usual commands work on them while they run:

```console
$ sonolux status
INSTANCE         MODE    OUTPUTS            PRESET  PALETTE  STATE    FPS  OPACITY
wallpaper-DP-1   stream  pipewire node 87   aurora  preset   playing  30   1.00
$ sonolux next -i wallpaper-DP-1
$ sonolux pause -i wallpaper-DP-1
```

A change made this way lasts until the wallpaper's settings change or Plasma restarts. For a lasting change, use the settings dialog.

## How it works, and what it costs

The Sonolux daemon draws the visualizer without a window, at the size of the screen times the resolution setting. It sends the frames to Plasma as a PipeWire video stream: a `stream` instance, see {doc}`configuration`. Plasma shows that stream with KPipeWire, the same way it shows window previews. When the music stops, the visuals fade out, the picture stays, and no more frames are sent. Pausing also stops the frames. While nobody watches the stream, nothing is drawn.

While it plays, the frames travel through main memory: the graphics card draws each frame, Sonolux reads it back, and Plasma uploads it again. At full resolution on a 4K screen that is about 1 GB of copying per second at 30 frames per second, which costs CPU time and power. *Half* resolution cuts that to a quarter, and on most screens the visuals stay soft and sharp enough. `render.desktop_fps` (30 by default) sets the frame rate. Handing frames over in graphics memory, without the copies, is planned.

The wallpaper asks the daemon for its stream every 30 seconds. That keeps the stream alive, and finds it again after the daemon or PipeWire restarted (a new stream, which the wallpaper connects to). Changing the resolution or the screen size keeps the same stream at a new size. The daemon stops a wallpaper visualizer 15 seconds after Plasma ends, or when nobody asked for it for two minutes, for example after you picked another wallpaper type.

The daemon draws the streams on a thread of their own, so a stream never slows down the visualizers in windows or on the desktop.

## When something is wrong

The wallpaper writes what went wrong in the bottom-left corner:

* **"Sonolux is not installed (no sonolux command)"**: the wallpaper runs the `sonolux` command that installed it. If you moved or reinstalled Sonolux, run `sonolux wallpaper install` again.
* **"KDE's PipeWire module for QML (kpipewire) is missing"**: install it (see above).
* **Any other message** comes from Sonolux itself, for example a picture it cannot read. `~/.cache/sonolux/daemon.log` (or `journalctl --user -u sonolux` when the service runs it) has the details.

You can watch a stream without Plasma, too:

```console
$ sonolux --json wallpaper open test --size 1280x720
{"instance":"test","node":87,"serial":1204,"width":1280,"height":720}
$ sonolux wallpaper close test
```

Any PipeWire video player that can connect to a node (by id, or better by its `object.serial`) shows it.

## Known limitations

* Two Sonolux wallpapers on the same screen (in two activities) share one visualizer: the settings of the one asked last win.
* To PipeWire, the streams are video sources, like screen casts. Programs that list every video source, not only cameras, may show them.
* If the wallpaper is removed while Sonolux keeps running, its visualizer stops within two minutes.

## GNOME and others

There is no GNOME wallpaper yet. On GNOME, and on every other desktop, a visualizer *on the desktop* with a picture under it comes closest: `layer = "desktop"`, `anchor = "fill"`, `background_image = "wallpaper"`. See {doc}`desktop-mode`.

## What was tested

The streams were checked with the real `sonolux` binary, PipeWire and WirePlumber: frames, sizes, pictures, pausing, nobody watching, and the clean-up (`tools/verify-stream.sh`). The wallpaper's own QML ran with KDE's PipeWire module from Plasma 5.27, with small stand-ins for Plasma's wallpaper and command APIs. It started the daemon, received the stream and showed it. KDE's PipeWire module from Plasma 6.6 showed the stream too, on PipeWire 1.6. It has **not** run inside a real Plasma 6 session yet: the settings dialog in particular has only been checked for syntax. Reports are welcome.
