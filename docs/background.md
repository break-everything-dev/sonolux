# Running in the background

For a desktop that dances without you doing anything, run Sonolux as a **background daemon**. The daemon starts your configured instances (by default one transparent desktop layer), listens for commands such as `sonolux next`, and sits idle at close to zero cost when nothing is playing.

## The easy way: `sonolux service enable`

```console
$ sonolux service enable
Installed ~/.config/systemd/user/sonolux.service
Sonolux is running (pid 4242) and will start at every login.
```

That installs a **systemd user service**, starts it now, and enables it for every login. Useful companions:

```console
$ sonolux service status           # installed? enabled? running?
$ sonolux service disable          # stop it and don't start at login
$ sonolux service uninstall        # remove it completely
$ journalctl --user -u sonolux     # its log, if something went wrong
$ systemctl --user restart sonolux # restart (for example after an update)
```

The service is called `sonolux.service`, runs `sonolux daemon --wait-for-display`, is tied to your graphical session (so it stops when you log out), and runs at a slightly lowered priority (`Nice=5`) so it never makes the desktop feel slower. It is restarted if it crashes, but not when you stop it on purpose, and not when another daemon is already running.

### How it starts at login

systemd starts the service when your session reaches `graphical-session.target`. By then your desktop should have told systemd which display it runs on (`WAYLAND_DISPLAY` or `DISPLAY`), but the target can come first: another user service that wants it and starts at login, before the compositor, is enough. So when the service starts without a display, Sonolux waits for one instead of giving up. It asks systemd again each time a job finishes, which happens many times while a desktop starts up, and starts as soon as the display is known, as if systemd had started it then. Meanwhile it uses no CPU, and `systemctl --user status sonolux` says what it is waiting for.

Services from Sonolux before this change were simply skipped in that case, for the whole session. Updating Sonolux with `tools/install.sh` also updates the service you enabled; otherwise, after an update, run `sonolux service install` once. `sonolux doctor` tells you when the service is from an older Sonolux.

### No systemd? Use autostart

On a system without systemd user sessions, Sonolux falls back to an XDG autostart entry (`~/.config/autostart/sonolux.desktop`), which KDE, GNOME and most other desktops honour. You can also ask for it explicitly:

```console
$ sonolux service enable --autostart
```

### Is it seeing my screen?

The daemon needs to know which display to draw on. Most desktops export `WAYLAND_DISPLAY` / `DISPLAY` to systemd at login, and `sonolux service enable` warns if they are missing (the service then waits for them; see above). If your desktop never tells systemd, run this once in your session:

```console
$ systemctl --user import-environment WAYLAND_DISPLAY DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
$ systemctl --user restart sonolux
```

## The manual way

```console
$ sonolux daemon              # in this terminal, Ctrl+C to stop
$ sonolux daemon --detach     # return to the prompt and keep running
$ sonolux quit                # stop it again
```

Only one daemon runs per user. The control commands find it through a socket in your runtime directory (`$XDG_RUNTIME_DIR/sonolux/sonolux.sock`); `--socket` or `SONOLUX_SOCKET` points them elsewhere, which also lets you run a second, independent daemon for testing.

## What the daemon does when nothing is happening

* **Silence.** After `render.silence_timeout` seconds (default 10) without sound, the visualizer fades out and stops drawing. It then only checks `render.idle_poll_hz` times per second (default 4) whether music has returned. Set `silence_timeout = 0` to disable this.
* **Paused.** `sonolux pause` stops drawing completely.
* **A full-screen app on top.** On X11, desktop layers pause while a full-screen game or video is focused (`render.pause_on_fullscreen_app`). On Wayland, compositors stop sending frame callbacks for hidden surfaces, which has the same effect.

See {doc}`performance` for the numbers you can tune.

## Keyboard shortcuts

Global shortcuts are a feature of your desktop, not of Sonolux; you tell the desktop to run a Sonolux command. The commands worth binding:

| Command | Does |
|---|---|
| `sonolux next` / `sonolux prev` | Switch visualization |
| `sonolux random` | Surprise me |
| `sonolux keep` / `sonolux keep --off` | Keep this visualization / let the playlist change it again |
| `sonolux toggle` | Pause or resume |
| `sonolux fullscreen --fallback-run` | Open full screen (starts a standalone one if the service is off) |
| `sonolux palette auto` | Slowly cycle colours |

```{tip}
Use the full path (for example `/home/you/.local/bin/sonolux`) if your desktop does not find `sonolux` on its `PATH`. This is common for shortcuts defined in GNOME when `~/.local/bin` is added by your shell's profile only.
```

### KDE Plasma

1. Open **System Settings** and go to **Keyboard** > **Shortcuts**.
2. Choose **Add New** > **Command or Script** (in Plasma 5: **Add Custom Shortcut** > **Command/URL**).
3. Type the command, for example `sonolux next`, and give it a name.
4. Click the shortcut button for the new entry and press your keys (for example `Meta+N`).

Repeat for each command. They take effect immediately.

### GNOME

1. Open **Settings** > **Keyboard** > **View and Customize Shortcuts** > **Custom Shortcuts**.
2. Press **Add Shortcut** (the `+` button), enter a name and the command (`sonolux next`), then set the keys.

Or from a terminal, which is handy for dotfiles. This defines `Super+N` for "next" (add more entries to the list for more shortcuts; list every path you want in `custom-keybindings`):

```console
$ K=org.gnome.settings-daemon.plugins.media-keys
$ P=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/sonolux-next/
$ gsettings set $K custom-keybindings "['$P']"
$ gsettings set $K.custom-keybinding:$P name 'Sonolux: next'
$ gsettings set $K.custom-keybinding:$P command 'sonolux next'
$ gsettings set $K.custom-keybinding:$P binding '<Super>n'
```

```{note}
`gsettings set` on an existing `custom-keybindings` list replaces it. If you already have custom shortcuts, read the current value first with `gsettings get $K custom-keybindings` and add yours to it.
```

### sway, Hyprland and other tiling compositors

Add lines to your compositor's config:

```text
# sway (~/.config/sway/config)
bindsym $mod+n exec sonolux next
bindsym $mod+Shift+n exec sonolux prev
bindsym $mod+p exec sonolux toggle

# Hyprland (~/.config/hypr/hyprland.conf)
bind = SUPER, N, exec, sonolux next
```

### Media keys and other tools

Anything that can run a command can drive Sonolux: `sxhkd`, `xbindkeys`, a StreamDeck, a phone app that can SSH, or a systemd timer running `sonolux random`. In scripts, `sonolux status --json` tells you the state, and `sonolux subscribe --json` streams events.

## The app menu entries

`tools/install.sh` also installs two launchers for your application menu: **Sonolux** (the control panel, with right-click actions *Open Full Screen* and *Next Visualization*) and **Sonolux Full Screen**.
