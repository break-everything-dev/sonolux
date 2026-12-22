#!/usr/bin/env python3
"""Generate Sonolux's synthetic test song (MIT, made from scratch).

The track exercises everything the analyzer and presets must handle:

    0-6 s    intro      soft pad only (low energy, no beats)
    6-22 s   groove     120 BPM four-on-the-floor, bass, chords, hats
    22-30 s  breakdown  pads + stereo arpeggio + noise riser (no kick)
    30-42 s  drop       full energy, sidechained, lead melody
    42-45 s  silence    digital silence (idle / fade-out handling)
    45-50 s  outro      plucks panned left/right (stereo checks)

Writes a 16-bit stereo WAV plus a JSON file with section markers and every
musical event (each kick, snare, hi-hat, bass note, chord and melody note,
and the riser), which review tools use to pick frames and to check that a
visualization answers what can be heard.

Usage: tools/gen_test_song.py [--out tools/out/test-song.wav] [--rate 44100]
"""

from __future__ import annotations

import argparse
import json
import wave
from pathlib import Path

import numpy as np

BPM = 120.0
BEAT = 60.0 / BPM
SECTIONS = [
    ("intro", 0.0, 6.0),
    ("groove", 6.0, 22.0),
    ("breakdown", 22.0, 30.0),
    ("drop", 30.0, 42.0),
    ("silence", 42.0, 45.0),
    ("outro", 45.0, 50.0),
]
DURATION = 50.0
# A minor: Am - F - C - G, two bars each (root MIDI notes).
PROGRESSION = [(57, "min"), (53, "maj"), (48, "maj"), (55, "maj")]
LEAD = [76, 74, 72, 74, 76, 79, 76, 74, 72, 71, 72, 74, 76, 74, 72, 69]


def midi_hz(n: float) -> float:
    return 440.0 * 2.0 ** ((n - 69) / 12.0)


def chord_notes(root: int, quality: str) -> list[int]:
    third = 3 if quality == "min" else 4
    return [root, root + third, root + 7, root + 12]


def chord_at(t: float) -> tuple[int, str]:
    bar = int(t / (4 * BEAT))
    return PROGRESSION[(bar // 2) % len(PROGRESSION)]


def one_pole_lowpass(x: np.ndarray, cutoff: float, rate: int) -> np.ndarray:
    """Simple one-pole low-pass, vectorised via scipy when present."""
    a = np.exp(-2.0 * np.pi * cutoff / rate)
    try:
        from scipy.signal import lfilter  # type: ignore

        return lfilter([1.0 - a], [1.0, -a], x)
    except ImportError:  # pragma: no cover - fallback without scipy
        y = np.empty_like(x)
        acc = 0.0
        for i, v in enumerate(x):
            acc = (1.0 - a) * v + a * acc
            y[i] = acc
        return y


class Mixer:
    def __init__(self, rate: int) -> None:
        self.rate = rate
        self.n = int(DURATION * rate)
        self.left = np.zeros(self.n)
        self.right = np.zeros(self.n)
        self.events: list[dict] = []

    def mark(self, start: float, kind: str, **extra: object) -> None:
        """Record a musical event (for review tools; does not change the audio)."""
        if start < DURATION:
            self.events.append({"t": round(float(start), 4), "kind": kind, **extra})

    def add(self, start: float, signal: np.ndarray, gain: float = 1.0, pan: float = 0.0) -> None:
        i = int(start * self.rate)
        if i >= self.n:
            return
        sig = signal[: self.n - i] * gain
        # constant-power pan, pan in -1..1
        angle = (pan + 1.0) * np.pi / 4.0
        self.left[i : i + len(sig)] += sig * np.cos(angle)
        self.right[i : i + len(sig)] += sig * np.sin(angle)

    def t(self, length: float) -> np.ndarray:
        return np.arange(int(length * self.rate)) / self.rate


def kick(m: Mixer, heavy: bool) -> np.ndarray:
    t = m.t(0.45)
    freq = 45.0 + (130.0 if heavy else 95.0) * np.exp(-t * 28.0)
    phase = 2 * np.pi * np.cumsum(freq) / m.rate
    body = np.sin(phase) * np.exp(-t * (6.5 if heavy else 9.0))
    click = np.random.default_rng(1).standard_normal(len(t)) * np.exp(-t * 300.0) * 0.3
    return body + click


def snare(m: Mixer) -> np.ndarray:
    t = m.t(0.3)
    noise = np.random.default_rng(2).standard_normal(len(t))
    noise = noise - one_pole_lowpass(noise, 1500.0, m.rate)
    tone = np.sin(2 * np.pi * 185.0 * t) * np.exp(-t * 30.0)
    return (noise * 0.7 + tone * 0.6) * np.exp(-t * 16.0)


def hat(m: Mixer, open_: bool) -> np.ndarray:
    t = m.t(0.35 if open_ else 0.06)
    noise = np.random.default_rng(3).standard_normal(len(t))
    noise = noise - one_pole_lowpass(noise, 7000.0, m.rate)
    return noise * np.exp(-t * (9.0 if open_ else 70.0))


def saw(freq: float, t: np.ndarray, detune: float = 0.0) -> np.ndarray:
    f = freq * (1.0 + detune)
    return 2.0 * ((t * f) % 1.0) - 1.0


def supersaw(m: Mixer, notes: list[int], length: float, cutoff: float) -> np.ndarray:
    t = m.t(length)
    out = np.zeros(len(t))
    for n in notes:
        for d in (-0.006, 0.0, 0.007):
            out += saw(midi_hz(n), t + d, d)
    out = one_pole_lowpass(out, cutoff, m.rate)
    env = np.minimum(1.0, t / 0.04) * np.minimum(1.0, (length - t) / 0.08)
    return out * env / (len(notes) * 3)


def pad(m: Mixer, notes: list[int], length: float) -> np.ndarray:
    t = m.t(length)
    out = np.zeros(len(t))
    for n in notes:
        for k, d in enumerate((-0.003, 0.004)):
            out += np.sin(2 * np.pi * midi_hz(n) * (1 + d) * t + k)
    lfo = 0.7 + 0.3 * np.sin(2 * np.pi * 0.25 * t)
    env = np.minimum(1.0, t / 1.2) * np.minimum(1.0, (length - t) / 1.2)
    return out * lfo * env / (len(notes) * 2)


def pluck(m: Mixer, note: int, length: float) -> np.ndarray:
    t = m.t(length)
    tone = saw(midi_hz(note), t) * 0.6 + np.sin(2 * np.pi * midi_hz(note) * t)
    tone = one_pole_lowpass(tone, 900.0 + 3000.0 * np.exp(-t * 4.0).mean(), m.rate)
    return tone * np.exp(-t * 7.0)


def bass_note(m: Mixer, note: int, length: float) -> np.ndarray:
    t = m.t(length)
    f = midi_hz(note - 12)
    sub = np.sin(2 * np.pi * f * t)
    grit = one_pole_lowpass(saw(f, t), 400.0, m.rate)
    env = np.minimum(1.0, t / 0.01) * np.exp(-t * 2.5)
    return (sub * 0.8 + grit * 0.5) * env


def render(rate: int) -> tuple[np.ndarray, np.ndarray, list[dict]]:
    m = Mixer(rate)
    beats = np.arange(0.0, DURATION, BEAT)

    def in_section(t: float, *names: str) -> bool:
        return any(s <= t < e for (n, s, e) in SECTIONS if n in names)

    # Intro + breakdown pads (whole bars).
    for bar_start in np.arange(0.0, DURATION, 4 * BEAT):
        root, q = chord_at(bar_start)
        notes = chord_notes(root, q)
        if in_section(bar_start, "intro"):
            m.add(bar_start, pad(m, notes, 4 * BEAT + 0.5), 0.35)
        if in_section(bar_start, "breakdown"):
            m.add(bar_start, pad(m, notes, 4 * BEAT + 0.5), 0.5)

    for b in beats:
        root, q = chord_at(b)
        notes = chord_notes(root, q)
        groove, drop = in_section(b, "groove"), in_section(b, "drop")
        if groove or drop:
            m.add(b, kick(m, heavy=drop), 0.95 if drop else 0.85)
            m.mark(b, "kick")
            beat_in_bar = int(round(b / BEAT)) % 4
            if beat_in_bar in (1, 3):
                m.add(b, snare(m), 0.45 if drop else 0.38)
                m.mark(b, "snare")
            for k in range(2):
                hb = b + k * BEAT / 2
                m.add(hb, hat(m, open_=(drop and k == 1)), 0.22 if k else 0.15, pan=0.35 if k else -0.35)
                m.mark(hb, "hat")
            for k in (0.5, 0.75) if drop else (0.5,):
                m.add(b + k * BEAT, bass_note(m, root, BEAT * 0.45), 0.55)
                m.mark(b + k * BEAT, "bass", midi=root - 12)
            m.add(b, bass_note(m, root, BEAT * 0.45), 0.6)
            m.mark(b, "bass", midi=root - 12)
            if beat_in_bar == 0:
                m.add(b, supersaw(m, notes, 4 * BEAT + 0.25, 1800.0 if groove else 3500.0), 0.55 if drop else 0.35)
                m.mark(b, "chord", midi=notes)
        if in_section(b, "breakdown"):
            for k in range(4):  # 16th-note arpeggio, alternating pan
                m.add(b + k * BEAT / 4, pluck(m, notes[k % 4] + 12, 0.25), 0.25, pan=-0.7 if k % 2 else 0.7)
                m.mark(b + k * BEAT / 4, "note", midi=notes[k % 4] + 12)
        if drop:
            idx = int(round((b - 30.0) / BEAT))
            m.add(b, pluck(m, LEAD[idx % len(LEAD)], BEAT * 0.9), 0.4, pan=0.15)
            m.mark(b, "note", midi=LEAD[idx % len(LEAD)])
        if in_section(b, "outro"):
            for k in range(2):
                m.add(b + k * BEAT / 2, pluck(m, notes[(k * 2) % 4] + 12, 0.6), 0.35, pan=-0.9 if k else 0.9)
                m.mark(b + k * BEAT / 2, "note", midi=notes[(k * 2) % 4] + 12)

    # Riser into the drop (noise sweep, 26-30 s).
    t = m.t(4.0)
    noise = np.random.default_rng(4).standard_normal(len(t))
    sweep = noise - one_pole_lowpass(noise, 300.0, rate)
    m.add(26.0, sweep * (t / 4.0) ** 2, 0.35)
    m.mark(26.0, "riser", end=30.0)

    # Sidechain pumping during the drop (duck everything but the kick slightly).
    tt = np.arange(m.n) / rate
    phase = (tt % BEAT) / BEAT
    duck = 1.0 - 0.45 * np.exp(-phase * 7.0)
    mask = (tt >= 30.0) & (tt < 42.0)
    m.left[mask] *= duck[mask]
    m.right[mask] *= duck[mask]

    # True digital silence.
    s, e = (int(x * rate) for x in (42.0, 45.0))
    m.left[s:e] = 0.0
    m.right[s:e] = 0.0

    peak = max(np.abs(m.left).max(), np.abs(m.right).max(), 1e-9)
    gain = 10 ** (-1.0 / 20.0) / peak
    events = sorted(m.events, key=lambda e: (e["t"], e["kind"]))
    return m.left * gain, m.right * gain, events


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=Path, default=Path(__file__).parent / "out" / "test-song.wav")
    parser.add_argument("--rate", type=int, default=44_100)
    args = parser.parse_args()

    left, right, events = render(args.rate)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    pcm = (np.stack([left, right], axis=1) * 32767.0).astype("<i2")
    with wave.open(str(args.out), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(args.rate)
        w.writeframes(pcm.tobytes())
    markers = {
        "bpm": BPM,
        "duration": DURATION,
        "sections": [{"name": n, "start": s, "end": e} for n, s, e in SECTIONS],
        # Good moments to sample frames for reviews.
        "review_times": [4.0, 14.0, 25.5, 33.0, 38.5, 43.5, 47.0],
        # Every event as heard: kind (kick, snare, hat, bass, chord, note,
        # riser), start time, MIDI note(s) where pitched, end for the riser.
        "events": events,
    }
    args.out.with_suffix(".json").write_text(json.dumps(markers, indent=2) + "\n")
    print(f"wrote {args.out} ({DURATION:.0f} s, {args.rate} Hz stereo) and markers ({len(events)} events)")


if __name__ == "__main__":
    main()
