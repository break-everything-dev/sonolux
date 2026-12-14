#!/usr/bin/env python3
"""Photosensitivity check for rendered visualizer frames (MIT).

Flags large, fast brightness flips ("flashes") in a sequence of PNG frames, in
the spirit of WCAG 2.x success criterion 2.3.1 (Three Flashes or Below
Threshold). It is a screening tool for preset authors, not a certified
analyzer: a PASS here does not prove a preset is safe for everyone.

Typical use: render a busy stretch of the test song at a small size, then check
every preset in one go:

    sonolux render --all --audio tools/out/test-song.wav --start 30 \\
        --duration 12 --fps 30 --size 160x90 --out tools/out/flash/
    tools/flash_check.py tools/out/flash/
    tools/flash_check.py tools/out/flash/ --field 0.33   # stricter, WCAG-sized field

FRAMES is either a directory of PNG frames (sorted by name) or a directory with
one such sub-directory per preset (what `sonolux render --all` writes).

Method, per pair of consecutive frames:

1. Convert each frame to WCAG relative luminance (linearised sRGB, Rec. 709
   weights, 0..1). Frames with alpha are composited over --background first
   (black is the worst case for bright flashes on a desktop overlay).
2. A pixel "changes" when its luminance moves by more than --delta (default
   0.2) and the darker of the two values is below 0.8 (WCAG ignores changes
   between two very bright states).
3. The change is a "swing" when the changed pixels cover at least --area
   (default 25 %) of the frame, or of the worst window of --field size if you
   ask for a smaller field (0.33 roughly matches WCAG's 10-degree field on a
   screen viewed from a normal distance). Brightening and darkening pixels are
   counted separately, so the swing has a direction.
4. Consecutive swings in the same direction merge into one transition (a ramp
   over several frames is one change, not many).
5. A flash is a pair of opposing transitions. In every 1-second window we count
   transitions; flashes = transitions // 2.

The same is done for saturated-red transitions (WCAG's red-flash rule: a pixel
is saturated red when R / (R + G + B) >= 0.8, and the transition counts when
(R - G - B) * 320 changes by more than 20).

Verdicts:
    FAIL  more than 3 flashes (or red flashes) in some 1-second window (WCAG).
    WARN  more than 3 transitions in some 1-second window: big areas flip
          between dark and bright faster than the house rule allows
          ("never more than ~3 times per second"), though not a WCAG failure.
    PASS  otherwise.

The report also gives mean-luminance statistics, so gentle but large
"breathing" (eased beat pulses) is visible even when it passes.

The frame rate comes from `render.json` (written by `sonolux render`) unless
--fps is given. Results depend on the render size when a preset draws lines or
glows in fixed pixel sizes, so check at the size you care about too.

Exit status: 0 when everything passes or warns, 1 when any sequence FAILs
(useful in CI), 2 when no frames are found. Needs Python 3.9+, numpy, Pillow.
"""

from __future__ import annotations

import argparse
import json
import sys
from dataclasses import asdict, dataclass
from pathlib import Path

import numpy as np
from PIL import Image

WCAG_FLASHES_PER_SECOND = 3
HOUSE_TRANSITIONS_PER_SECOND = 3
DARKER_LIMIT = 0.8
RED_RATIO = 0.8
RED_DELTA = 20.0
DEFAULT_FPS = 30.0
BACKGROUNDS = {"black": 0.0, "white": 1.0, "grey": 0.5}


@dataclass
class Result:
    """Flash statistics for one frame sequence."""

    name: str
    frames: int
    mean_luma_min: float
    mean_luma_max: float
    max_mean_step: float
    max_changed_area: float
    transitions_total: int
    max_transitions_per_s: int
    max_flashes_per_s: int
    max_red_flashes_per_s: int
    verdict: str


def srgb_to_linear(c: np.ndarray) -> np.ndarray:
    """Convert sRGB values in 0..1 to linear light."""
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def load_frame(path: Path, background: float) -> np.ndarray:
    """Load a PNG as float RGB in 0..1 (sRGB), composited over a grey level."""
    with Image.open(path) as img:
        rgba = np.asarray(img.convert("RGBA"), dtype=np.float32) / 255.0
    rgb, alpha = rgba[..., :3], rgba[..., 3:4]
    # Sonolux writes straight (non-premultiplied) alpha in PNGs.
    return rgb * alpha + background * (1.0 - alpha)


def relative_luminance(rgb: np.ndarray) -> np.ndarray:
    """WCAG relative luminance of sRGB pixels."""
    lin = srgb_to_linear(rgb)
    return 0.2126 * lin[..., 0] + 0.7152 * lin[..., 1] + 0.0722 * lin[..., 2]


def red_level(rgb: np.ndarray) -> np.ndarray:
    """WCAG saturated-red measure: (R - G - B) * 320 where R / sum >= 0.8, else 0."""
    total = rgb.sum(axis=-1)
    ratio = np.divide(rgb[..., 0], total, out=np.zeros_like(total), where=total > 1e-6)
    level = np.maximum((rgb[..., 0] - rgb[..., 1] - rgb[..., 2]) * 320.0, 0.0)
    return np.where(ratio >= RED_RATIO, level, 0.0)


def worst_window_fraction(mask: np.ndarray, field: float) -> float:
    """Largest fraction of `mask` set inside any window of `field` x frame size."""
    if field >= 1.0:
        return float(mask.mean())
    h, w = mask.shape
    wh, ww = max(1, round(h * field)), max(1, round(w * field))
    integral = np.pad(mask.astype(np.int32).cumsum(0).cumsum(1), ((1, 0), (1, 0)))
    sums = (
        integral[wh:, ww:] - integral[:-wh, ww:] - integral[wh:, :-ww] + integral[:-wh, :-ww]
    )
    return float(sums.max()) / (wh * ww)


def swing_direction(up: np.ndarray, down: np.ndarray, area: float, field: float) -> int:
    """+1 for a large brightening, -1 for a large darkening, 0 for neither."""
    f_up, f_down = worst_window_fraction(up, field), worst_window_fraction(down, field)
    if max(f_up, f_down) < area:
        return 0
    return 1 if f_up >= f_down else -1


def merge_transitions(directions: list[int]) -> list[int]:
    """Frame indices where a transition starts; same-direction runs merge."""
    starts, previous = [], 0
    for i, d in enumerate(directions):
        if d != 0 and d != previous:
            starts.append(i)
        previous = d
    return starts


def max_in_window(starts: list[int], window: int) -> int:
    """Most transition starts inside any `window`-frame span."""
    best, lo = 0, 0
    for hi, s in enumerate(starts):
        while s - starts[lo] >= window:
            lo += 1
        best = max(best, hi - lo + 1)
    return best


def sequence_fps(frames_dir: Path, override: float | None) -> float:
    """Frame rate: --fps if given, else `render.json` (from `sonolux render`), else 30."""
    if override:
        return override
    try:
        return float(json.loads((frames_dir / "render.json").read_text())["fps"])
    except (OSError, ValueError, KeyError, TypeError):
        return DEFAULT_FPS


def analyse(name: str, paths: list[Path], fps: float, args: argparse.Namespace) -> Result:
    """Compute flash statistics for one ordered list of frames."""
    background = BACKGROUNDS[args.background]
    window = max(1, round(fps))
    means, luma_dirs, red_dirs, changed = [], [], [], []
    prev_l = prev_r = None
    for path in paths:
        rgb = load_frame(path, background)
        lum, red = relative_luminance(rgb), red_level(rgb)
        means.append(float(lum.mean()))
        if prev_l is not None:
            diff = lum - prev_l
            darker_ok = np.minimum(lum, prev_l) < DARKER_LIMIT
            up = (diff > args.delta) & darker_ok
            down = (diff < -args.delta) & darker_ok
            changed.append(worst_window_fraction(up | down, args.field))
            luma_dirs.append(swing_direction(up, down, args.area, args.field))
            rdiff = red - prev_r
            red_dirs.append(
                swing_direction(rdiff > RED_DELTA, rdiff < -RED_DELTA, args.area, args.field)
            )
        prev_l, prev_r = lum, red

    starts = merge_transitions(luma_dirs)
    max_trans = max_in_window(starts, window)
    max_flashes = max_trans // 2
    max_red = max_in_window(merge_transitions(red_dirs), window) // 2
    if max_flashes > WCAG_FLASHES_PER_SECOND or max_red > WCAG_FLASHES_PER_SECOND:
        verdict = "FAIL"
    elif max_trans > HOUSE_TRANSITIONS_PER_SECOND:
        verdict = "WARN"
    else:
        verdict = "PASS"
    steps = np.abs(np.diff(means)) if len(means) > 1 else np.zeros(1)
    return Result(
        name=name,
        frames=len(paths),
        mean_luma_min=round(min(means), 4),
        mean_luma_max=round(max(means), 4),
        max_mean_step=round(float(steps.max()), 4),
        max_changed_area=round(max(changed, default=0.0), 4),
        transitions_total=len(starts),
        max_transitions_per_s=max_trans,
        max_flashes_per_s=max_flashes,
        max_red_flashes_per_s=max_red,
        verdict=verdict,
    )


def find_sequences(root: Path) -> list[tuple[str, list[Path]]]:
    """One (name, frames) pair for `root` itself or for each sub-directory."""
    own = sorted(root.glob("*.png"))
    if own:
        return [(root.name, own)]
    seqs = []
    for sub in sorted(p for p in root.iterdir() if p.is_dir()):
        frames = sorted(sub.glob("*.png"))
        if len(frames) >= 2:
            seqs.append((sub.name, frames))
    return seqs


def print_table(results: list[Result]) -> None:
    """Human-readable report, one row per sequence."""
    header = (
        f"{'sequence':<22} {'frames':>6} {'luma min-max':>13} {'max step':>8} "
        f"{'max area':>8} {'trans/s':>7} {'flash/s':>7} {'red/s':>5}  verdict"
    )
    print(header)
    print("-" * len(header))
    for r in results:
        print(
            f"{r.name:<22} {r.frames:>6} {r.mean_luma_min:>6.3f}-{r.mean_luma_max:<6.3f} "
            f"{r.max_mean_step:>8.3f} {r.max_changed_area:>8.1%} {r.max_transitions_per_s:>7} "
            f"{r.max_flashes_per_s:>7} {r.max_red_flashes_per_s:>5}  {r.verdict}"
        )


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    """Command-line options."""
    parser = argparse.ArgumentParser(
        description=__doc__.split("\n\n")[0],
        epilog="See the docstring at the top of this file for the method and verdicts.",
    )
    add = parser.add_argument
    add("frames", type=Path, help="frame directory, or one sub-directory per preset")
    add("--fps", type=float, help="frame rate (default: from render.json, else 30)")
    add("--delta", type=float, default=0.2, help="per-pixel luminance change that counts (0.2)")
    add("--area", type=float, default=0.25, help="fraction of the field that must change (0.25)")
    add(
        "--field",
        type=float,
        default=1.0,
        help="field size as a fraction of frame width and height: 1 = whole frame (default), "
        "0.33 ~ WCAG's 10-degree field",
    )
    add(
        "--background",
        choices=sorted(BACKGROUNDS),
        default="black",
        help="what transparent frames are composited over (black)",
    )
    add("--json", action="store_true", help="print JSON instead of a table")
    args = parser.parse_args(argv)
    if not args.frames.is_dir():
        parser.error(f"{args.frames} is not a directory")
    return args


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    seqs = find_sequences(args.frames)
    if not seqs:
        print(f"error: no PNG frames found in {args.frames}", file=sys.stderr)
        return 2
    results = [
        analyse(name, paths, sequence_fps(paths[0].parent, args.fps), args) for name, paths in seqs
    ]
    if args.json:
        print(json.dumps([asdict(r) for r in results], indent=2))
    else:
        print_table(results)
    return 1 if any(r.verdict == "FAIL" for r in results) else 0


if __name__ == "__main__":
    sys.exit(main())
