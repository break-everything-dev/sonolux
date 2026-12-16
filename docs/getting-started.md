# Getting started

Sonolux has one engine and three ways to talk to it. Pick whichever suits the moment; they all control the same thing.

| | What | Good for |
|---|---|---|
| **The control panel** | `sonolux-gui`, a small window with buttons, a gallery and settings | Browsing, tuning, and everyone who prefers clicking |
| **The command line** | `sonolux next`, `sonolux set aurora`, ... | Scripts, keyboard shortcuts, remote control |
| **The background service** | `sonolux service enable`, then forget about it | A desktop that dances every time you press play |

## Your first visualization in 60 seconds

First, check the plumbing:

```console
$ sonolux doctor
```

Green ticks mean you are good. Warnings are usually harmless (for instance "software rendering is slow" on a machine without a GPU driver). Red crosses come with a hint that says what to do.

Now play some music in any player, and try a visualization in a normal window, which is the safest first run:

```console
$ sonolux run --mode window --preset aurora
```

Close the window (or press `Q`, or `Ctrl+C` in the terminal) when you have seen enough. If you see nothing move, the problem is almost always audio: see {doc}`audio`.

No music handy? Use the built-in test song, which needs no audio server at all:

```console
$ sonolux run --mode window --audio-backend synthetic
```

## Put it on your desktop

Start the background service. It launches the visualizer now and again at every login:

```console
$ sonolux service enable
```

By default you get a transparent strip along the bottom 35 % of every monitor, on top of your windows, and clicks pass straight through it to the window underneath. Full-screen apps such as video and games cover it. If you would rather have it behind your windows, like a desktop widget, run `sonolux layer desktop`. From here on, steer it from anywhere:

```console
$ sonolux next            # next visualization
$ sonolux set galaxy      # a specific one
$ sonolux pause           # take a break (uses no CPU or GPU while paused)
$ sonolux status          # what is it doing?
```

```{note}
**Commands without `-i` act on every running instance.** If you also have a full-screen view open, `sonolux next` changes both. Add `-i NAME` to pick one (`sonolux next -i desktop`; names are in `sonolux list instances`). When a command changed more than one instance, it tells you. See {doc}`cli`.
```

Visualizations marked *desktop-ready* in the {doc}`gallery <visualizations/index>` are the ones that stay transparent. The others show up in window and full-screen modes.

To stop it for good:

```console
$ sonolux service disable
```

## Go full screen

```console
$ sonolux fullscreen
```

An opaque, colourful visualizer fills your primary monitor. `Esc` closes it. More in {doc}`fullscreen-mode`.

## Open the control panel

```console
$ sonolux-gui          # or: sonolux gui, or find "Sonolux" in your application menu
```

If the service is not running, the panel offers a "Start Sonolux" button. See {doc}`gui`.

## Make it yours

* Pick colours: `sonolux palette ocean` (see them all with `sonolux list palettes`).
* Tweak a visualization: `sonolux param --list` shows what you can change, with ranges; `sonolux param speed 1.5` changes one live.
* Move or resize the desktop layer, change the opacity, add a second instance on another monitor: {doc}`desktop-mode`.
* Everything lives in one TOML file; `sonolux config init` writes a commented starting point (or `sonolux config example` prints it if you already have a file) and `sonolux config edit` opens it. {doc}`configuration` documents every key.

## What next

* {doc}`cli` for every command with examples.
* {doc}`background` to bind keyboard shortcuts such as `Super+N` to "next visualization".
* {doc}`troubleshooting` if anything misbehaves.
