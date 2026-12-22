#!/usr/bin/env python3
"""Build a review packet: what a visualization does at each musical event.

A reviewer who cannot watch a video with its sound (a review agent, or a
person reading a pull request) gets, for each version of a preset:

* ``<label>-timeline.png``: how much the picture changes from frame to frame
  (the whole picture, and the spot that changes most, which catches small
  local responses such as a drop on water), over the whole song and zoomed
  into a few seconds of each part, with every kick, snare, hi-hat, note and
  the riser drawn underneath. Spikes that line up with events mean the music
  shows; motion without events is motion that does not follow the music.
* ``<label>-strips.png``: consecutive frames around a moment in each part of
  the song (drums, piano, the riser building, the drop), each captioned with
  its time and the events that started since the previous frame.
* ``<label>-overview.png``: one frame every 1.5 s, for the overall look.
* ``summary.json``: per version, how strongly the picture responds to each
  kind of event, relative to its own motion between events.

The song is ``tools/gen_test_song.py``'s; its JSON lists every event. Videos
come from ``sonolux render ... --audio <song>.wav --out X.mp4`` (frame i
shows the music up to i / fps). For a video from an older build, whose frames
ran one frame ahead, add ``@1`` to shift its frames by one.

    python3 tools/gen_test_song.py --rate 48000 --out tools/out/test-song.wav
    sonolux render --preset ripples --audio tools/out/test-song.wav \\
        --duration 42 --size 640x360 --gpu software --out tools/out/now.mp4
    tools/review_packet.py --markers tools/out/test-song.json \\
        --video now=tools/out/now.mp4 --video before=old.mp4@1 --out tools/out/packet/

See ``.claude/agents/visual-reviewer.md`` for how a review agent uses it.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import cv2
import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
from PIL import Image, ImageDraw, ImageFont

# Lanes drawn under the motion curve, top to bottom.
LANES = ["kick", "snare", "hat", "bass", "chord", "note"]
LANE_COLOURS = {
    "kick": "#d62728",
    "snare": "#ff7f0e",
    "hat": "#bcbd22",
    "bass": "#8c564b",
    "chord": "#9467bd",
    "note": "#1f77b4",
}
# Zoomed windows (start, end, title) and strip anchors (title, start, step
# in frames or seconds, count).
ZOOMS = [(14.0, 16.0, "Drums"), (24.0, 26.0, "Piano"), (26.0, 30.0, "Riser"), (34.0, 36.0, "Drop")]
STRIPS = [
    ("Drums: kick + snare at 14.5 s", 14.40, None, 14),
    ("Piano: a note every 125 ms", 24.0, None, 14),
    ("Riser building, one frame per 0.5 s", 26.0, 0.5, 9),
    ("Drop: kick + snare + melody at 34.5 s", 34.40, None, 14),
]
MAX_SECONDS = 600.0


def font(size: int) -> ImageFont.ImageFont:
    for name in ("DejaVuSans.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "Arial.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            continue
    return ImageFont.load_default()


def read_video(path: Path, until: float, shift_frames: int) -> tuple[list[np.ndarray], np.ndarray, float]:
    """Frames (RGB, uint8), their music times, and the frame rate."""
    cap = cv2.VideoCapture(str(path))
    if not cap.isOpened():
        sys.exit(f"cannot open {path}")
    fps = cap.get(cv2.CAP_PROP_FPS) or 30.0
    if not (1.0 <= fps <= 240.0):
        sys.exit(f"{path}: implausible frame rate {fps}")
    frames = []
    while len(frames) / fps < min(until, MAX_SECONDS):
        ok, bgr = cap.read()
        if not ok:
            break
        frames.append(cv2.cvtColor(bgr, cv2.COLOR_BGR2RGB))
    cap.release()
    if len(frames) < 2:
        sys.exit(f"{path}: no frames")
    times = (np.arange(len(frames)) + shift_frames) / fps
    return frames, times, fps


def motion(frames: list[np.ndarray]) -> tuple[np.ndarray, np.ndarray]:
    """Change from the previous frame, 0..255 per pixel and channel (colour
    changes count, not just brightness), at 160 px wide: the mean over the
    whole picture, and the mean over the 10x10 px block that changed most."""
    small = [cv2.resize(f, (160, max(10, 160 * f.shape[0] // f.shape[1])), interpolation=cv2.INTER_AREA) for f in frames]
    whole, spot = np.zeros(len(small)), np.zeros(len(small))
    for i in range(1, len(small)):
        d = cv2.absdiff(small[i], small[i - 1]).astype(np.float32).mean(axis=2)
        whole[i] = d.mean()
        h, w = (d.shape[0] // 10) * 10, (d.shape[1] // 10) * 10
        spot[i] = d[:h, :w].reshape(h // 10, 10, w // 10, 10).mean(axis=(1, 3)).max()
    return whole, spot


def section_at(markers: dict, t: float) -> str:
    for s in markers["sections"]:
        if s["start"] <= t < s["end"]:
            return s["name"]
    return ""


def timeline(label: str, times: np.ndarray, mot: np.ndarray, spot: np.ndarray, markers: dict, until: float, out: Path) -> None:
    events = [e for e in markers["events"] if e["t"] < until]
    fig = plt.figure(figsize=(16, 9), dpi=90)
    grid = fig.add_gridspec(3, 4, height_ratios=[1.0, 0.18, 1.0], hspace=0.45, wspace=0.18)

    def draw(ax, ax_lanes, start: float, end: float, title: str, show_sections: bool) -> None:
        m = (times >= start) & (times <= end)
        ax.plot(times[m], spot[m], color="#4a90d9", lw=0.7, label="busiest spot")
        ax.plot(times[m], mot[m], color="black", lw=0.9, label="whole picture")
        top = max(1.0, float(spot[(times >= 0) & (times <= until)].max()) * 1.05)
        ax.set_ylim(0, top)
        ax.set_xlim(start, end)
        ax.set_title(title, fontsize=10, loc="left")
        ax.set_ylabel("change per frame", fontsize=8)
        ax.tick_params(labelsize=7)
        for e in events:
            if e["kind"] == "riser" and e["t"] < end and e.get("end", e["t"]) > start:
                ax.axvspan(max(e["t"], start), min(e["end"], end), color="#17becf", alpha=0.12, lw=0)
        if show_sections:
            for s in markers["sections"]:
                if s["start"] < end and s["end"] > start:
                    ax.axvline(s["start"], color="grey", lw=0.6, ls="--")
                    ax.text(max(s["start"], start) + 0.1, top * 0.93, s["name"], fontsize=8, color="grey")
        for lane, kind in enumerate(LANES):
            ts = [e["t"] for e in events if e["kind"] == kind and start <= e["t"] <= end]
            ax_lanes.vlines(ts, lane + 0.15, lane + 0.85, color=LANE_COLOURS[kind], lw=1.0 if end - start > 5 else 1.6)
        ax_lanes.set_xlim(start, end)
        ax_lanes.set_ylim(len(LANES), 0)
        ax_lanes.set_yticks([i + 0.5 for i in range(len(LANES))], LANES, fontsize=6)
        ax_lanes.tick_params(labelsize=6)

    big = fig.add_subplot(grid[0, :])
    big_lanes = big.inset_axes([0.0, -0.55, 1.0, 0.42])
    draw(big, big_lanes, 0.0, until, f"{label}: picture change over the whole song (riser shaded)", True)
    big.legend(loc="upper right", fontsize=8)
    for i, (start, end, title) in enumerate(ZOOMS):
        ax = fig.add_subplot(grid[2, i])
        lanes = ax.inset_axes([0.0, -0.62, 1.0, 0.45])
        draw(ax, lanes, start, end, f"{title} ({start:g}-{end:g} s)", False)
    fig.savefig(out, bbox_inches="tight")
    plt.close(fig)


def caption_events(markers: dict, t0: float, t1: float) -> str:
    """Events that started in (t0, t1], as short words."""
    words = []
    for e in markers["events"]:
        if t0 < e["t"] <= t1:
            k = e["kind"]
            if k in ("bass", "chord"):
                continue
            if k == "note":
                n = int(e["midi"])
                k = f"note {['C','C#','D','D#','E','F','F#','G','G#','A','A#','B'][n % 12]}{n // 12 - 1}"
            words.append(k.upper() if k in ("kick", "snare") else k)
    return " ".join(dict.fromkeys(words))


def k_riser(e: dict, t: float) -> bool:
    return e["kind"] == "riser" and e["t"] <= t < e["end"]


def strips(label: str, frames: list[np.ndarray], times: np.ndarray, fps: float, markers: dict, out: Path) -> None:
    w = 300
    h = max(1, w * frames[0].shape[0] // frames[0].shape[1])
    cap_h, row_title = 30, 20
    rows = []
    for title, start, step, count in STRIPS:
        if step is None:
            first = int(np.searchsorted(times, start))
            idx = list(range(first, min(first + count, len(frames))))
        else:
            idx = [int(np.searchsorted(times, start + k * step)) for k in range(count)]
            idx = [i for i in idx if i < len(frames)]
        if not idx:
            continue
        per_row = 7
        lines = [idx[i : i + per_row] for i in range(0, len(idx), per_row)]
        canvas = Image.new("RGB", (per_row * (w + 4) + 4, row_title + len(lines) * (h + cap_h + 4)), (20, 20, 24))
        d = ImageDraw.Draw(canvas)
        d.text((6, 3), title, fill=(230, 230, 230), font=font(14))
        for r, line in enumerate(lines):
            for c, i in enumerate(line):
                x, y = 4 + c * (w + 4), row_title + r * (h + cap_h + 4)
                canvas.paste(Image.fromarray(frames[i]).resize((w, h), Image.LANCZOS), (x, y))
                prev_t = times[i] - (step if step else 1.0 / fps)
                ev = caption_events(markers, prev_t, times[i])
                riser = any(k_riser(e, times[i]) for e in markers["events"])
                d.text((x + 2, y + h + 1), f"{times[i]:.2f} s{'  (riser)' if riser else ''}", fill=(200, 200, 200), font=font(11))
                d.text((x + 2, y + h + 14), ev or "-", fill=(255, 210, 120) if ev else (120, 120, 120), font=font(11))
        rows.append(canvas)
    total = Image.new("RGB", (max(r.width for r in rows), sum(r.height for r in rows) + 6 * len(rows)), (10, 10, 12))
    y = 0
    for r in rows:
        total.paste(r, (0, y))
        y += r.height + 6
    ImageDraw.Draw(total).text((total.width - 200, 4), label, fill=(255, 255, 255), font=font(16))
    total.save(out)


def overview(label: str, frames: list[np.ndarray], times: np.ndarray, markers: dict, until: float, out: Path) -> None:
    picks = [int(np.searchsorted(times, t)) for t in np.arange(0.75, until, 1.5)]
    picks = [i for i in picks if i < len(frames)]
    w = 200
    h = max(1, w * frames[0].shape[0] // frames[0].shape[1])
    cols = 7
    rows = (len(picks) + cols - 1) // cols
    canvas = Image.new("RGB", (cols * (w + 4) + 4, 24 + rows * (h + 18)), (20, 20, 24))
    d = ImageDraw.Draw(canvas)
    d.text((6, 4), f"{label}: one frame every 1.5 s", fill=(230, 230, 230), font=font(14))
    for n, i in enumerate(picks):
        x, y = 4 + (n % cols) * (w + 4), 24 + (n // cols) * (h + 18)
        canvas.paste(Image.fromarray(frames[i]).resize((w, h), Image.LANCZOS), (x, y))
        d.text((x + 2, y + h + 2), f"{times[i]:.1f} s {section_at(markers, times[i])}", fill=(200, 200, 200), font=font(11))
    canvas.save(out)


def responses(times: np.ndarray, mot: np.ndarray, markers: dict) -> dict:
    """How the picture answers each kind of event, per part of the song.

    For an event at t: the largest change in the 150 ms after it, divided by
    the median change of that part of the song (1 = no response; 2 = twice
    the usual change). The riser: correlation of the picture's change
    (smoothed over 0.5 s) with the riser's loudness over 24-30 s. Positive
    means the picture livens as the riser builds.
    """
    out: dict = {}
    parts = {"groove": ["kick", "snare", "hat"], "breakdown": ["note"], "drop": ["kick", "snare", "note"]}
    for part, kinds in parts.items():
        sec = next((s for s in markers["sections"] if s["name"] == part), None)
        if sec is None:
            continue
        in_sec = (times >= sec["start"]) & (times < sec["end"])
        base = float(np.median(mot[in_sec])) if in_sec.any() else 0.0
        res = {"median_change": round(base, 2)}
        for kind in kinds:
            ratios = []
            for e in markers["events"]:
                if e["kind"] == kind and sec["start"] + 0.5 <= e["t"] < sec["end"]:
                    m = (times > e["t"]) & (times <= e["t"] + 0.15)
                    if m.any():
                        ratios.append(float(mot[m].max()) / max(base, 0.05))
            if ratios:
                res[f"{kind}_response"] = round(float(np.median(ratios)), 2)
        out[part] = res
    riser = next((e for e in markers["events"] if e["kind"] == "riser"), None)
    if riser:
        m = (times >= riser["t"] - 2.0) & (times < riser["end"])
        if m.sum() > 10:
            k = max(1, round(0.5 / max(float(times[1] - times[0]), 1e-3)))
            smooth = np.convolve(mot, np.ones(k) / k, mode="same")
            env = np.clip((times - riser["t"]) / (riser["end"] - riser["t"]), 0.0, 1.0) ** 2
            if smooth[m].std() > 1e-9:
                out["riser_follow"] = round(float(np.corrcoef(smooth[m], env[m])[0, 1]), 2)
    return out


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--markers", type=Path, required=True, help="the song's JSON from gen_test_song.py")
    ap.add_argument("--video", action="append", required=True, help="LABEL=path.mp4[@frames]; repeat per version")
    ap.add_argument("--until", type=float, default=42.0, help="seconds of video to review (default 42)")
    ap.add_argument("--out", type=Path, required=True)
    args = ap.parse_args()
    markers = json.loads(args.markers.read_text())
    if "events" not in markers:
        sys.exit(f"{args.markers} has no events: regenerate it with tools/gen_test_song.py")
    args.out.mkdir(parents=True, exist_ok=True)
    summary = {}
    for spec in args.video:
        label, _, rest = spec.partition("=")
        path, _, shift = rest.partition("@")
        if not label or not path or not label.replace("-", "").replace("_", "").isalnum():
            sys.exit(f"bad --video {spec!r}: use LABEL=path.mp4[@frames] with a plain label")
        frames, times, fps = read_video(Path(path), args.until, int(shift or 0))
        mot, spot = motion(frames)
        timeline(label, times, mot, spot, markers, args.until, args.out / f"{label}-timeline.png")
        strips(label, frames, times, fps, markers, args.out / f"{label}-strips.png")
        overview(label, frames, times, markers, args.until, args.out / f"{label}-overview.png")
        summary[label] = {"whole_picture": responses(times, mot, markers), "busiest_spot": responses(times, spot, markers)}
        print(f"{label}: {summary[label]}")
    (args.out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")


if __name__ == "__main__":
    main()
