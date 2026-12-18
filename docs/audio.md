# Audio setup and troubleshooting

Sonolux does not play your music; it **listens** to it. By default it captures the *monitor* of your default output, which is a copy of whatever is going to your speakers or headphones. That means it works with every player, with browsers, games and videos, and needs no plug-in.

## How it chooses a source

With `audio.backend = "auto"` (the default) Sonolux

1. connects to **PipeWire** natively if a PipeWire server answers,
2. else to **PulseAudio**, which also covers PipeWire systems that provide `pipewire-pulse`.

Nothing else to configure for most desktops. `sonolux doctor` tells you what it found:

```console
$ sonolux doctor
...
Audio
  · pipewire: no PipeWire server: Creation failed
  · pulse: cannot connect: Access denied
  · fifo: no FIFO at /tmp/mpd.fifo (configure audio.fifo_path)
  ✗ no PipeWire or PulseAudio server answers
    → start your sound server, or set audio.backend = "fifo" (MPD) or "synthetic" to test
```

(That sample is from a machine with no sound server at all. On a normal desktop you will see ticks.) While the daemon runs, `sonolux status` shows the active backend and source, and the control panel's *Now playing* page shows live meters.

If you switch the default output (for example plugging in headphones), Sonolux follows it: both backends re-check the default output and move over.

## PipeWire and PulseAudio

The defaults just work. To pin a backend or a source:

```toml
[audio]
backend = "pipewire"      # or "pulse"
# Optional: follow a specific source instead of the default output.
device = "alsa_output.usb-Example_Speakers-00.analog-stereo.monitor"
```

To find source names:

```console
$ pactl list short sources
```

Names ending in `.monitor` capture what a specific *output* is playing. Other names (a microphone, a line-in) capture that device. With the native PipeWire backend, a name ending in `.monitor` is treated the same way, and other names are looked up as PipeWire node names.

```{tip}
Use the monitor of your *real* output (speakers or headphones), not of a virtual or null sink, unless that is where your player sends its sound.
```

## MPD (via a FIFO)

If you play music with [MPD](https://www.musicpd.org/), it can feed Sonolux through a named pipe, which keeps working even when no sound server is running. In `mpd.conf` add:

```text
audio_output {
    type    "fifo"
    name    "Sonolux"
    path    "/tmp/mpd.fifo"
    format  "44100:16:2"
}
```

Restart MPD, then tell Sonolux:

```toml
[audio]
backend = "fifo"
fifo_path = "/tmp/mpd.fifo"
fifo_sample_rate = 44100
```

The FIFO carries raw 16-bit stereo samples with no header, so `format` in MPD and `fifo_sample_rate` here must agree. Sonolux keeps its own end of the pipe open, so restarting MPD does not confuse it. If you change the FIFO path, change it on both sides.

## Playing a file, or a test signal

Handy for trying Sonolux without any sound server, or for checking a visualization:

```console
$ sonolux run --mode window --audio-file song.flac        # plays the file through the analyzer
$ sonolux run --mode window --audio-backend synthetic     # a built-in 120 BPM test song
```

`sonolux render` always works from a file (or the built-in song) and needs no audio server.

## When it hears nothing

Work through these in order:

1. **Is something actually playing?** Sonolux idles after `render.silence_timeout` seconds (10 by default) of silence, and the visual fades out. Press play; it wakes within a fraction of a second.
2. **Run `sonolux doctor`.** Look at the *Audio* section. "no PipeWire or PulseAudio server answers" means the sound server is not running or not reachable from where Sonolux runs. If you started Sonolux as a systemd service, check `systemctl --user status pipewire pipewire-pulse` (or `pulseaudio`).
3. **"no monitor of the default output found" / "no monitor sources".** Select an output device in your desktop's sound settings, or set `audio.device` to a monitor name from `pactl list short sources`.
4. **Wrong output.** The visualizer follows the *default* output. If your music plays on another device, change the default in your sound settings, or set `audio.device` to that device's monitor.
5. **Try the other backend.** Set `backend = "pulse"` if native PipeWire misbehaves, or `"pipewire"` if you want to rule out the Pulse layer. Restart the daemon (`sonolux quit`, then `sonolux daemon`) or use `sonolux reload`.
6. **Test without audio.** `sonolux run --mode window --audio-backend synthetic`: if that moves, audio capture is the problem, not drawing.


## It reacts too little, or too much

Tuning knobs, all in `[analysis]` and described in {doc}`configuration`:

| Symptom | Try |
|---|---|
| Quiet music barely moves things | raise `sensitivity` (or press `Up` in a window), keep `auto_gain = true` |
| Everything is jumpy | raise `attack` and `decay` (both smooth the motion), or lower `sensitivity` |
| Misses beats | raise `beat_sensitivity` |
| Sees beats that are not there | lower `beat_sensitivity` |
| Bass looks mushy | raise `fft_size` to 8192 |
| Motion stays slow in loud parts | raise `music_time_reactivity` |

## How audio is analysed

If you are curious: the audio thread fills a lock-free ring buffer; the main thread takes a Hann-windowed FFT, groups it on a logarithmic frequency axis (30 Hz to 16 kHz by default), applies automatic gain and smoothing, and derives band energies, onsets, beats, a tempo estimate, and where the sound sits between your speakers (left, right, or spread wide). Visualizations read all of this. The details are in the developer docs: {doc}`dev/audio`.
