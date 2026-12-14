#!/usr/bin/env python3
"""Build a labelled contact sheet of preset frame strips for reviewers.

Input is a directory written by `sonolux render` with one sub-directory per
preset, for example:

    sonolux render --all --audio tools/out/test-song.wav \\
        --times 4,14,25.5,33,38.5,43.5,47 --size 480x270 --out tools/out/strips/
    tools/review_sheet.py tools/out/strips/ --markers tools/out/test-song.json \\
        --out tools/out/review.png

Each preset becomes one row: a label panel (name, id, category, transparent or
opaque, cost) followed by its frames in time order, each captioned with its
time (and the song section, with --markers). Transparent frames are shown over
a checkerboard so reviewers can judge the alpha channel.

Preset metadata comes from `render.json` in each preset directory (written by
`sonolux render`), falling back to `presets/<id>/preset.toml`.

With more presets than --rows-per-page, several pages are written
(review-1.png, review-2.png, ...).
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

BACKGROUND = (18, 18, 24)
PANEL = (30, 31, 40)
TEXT = (236, 236, 242)
MUTED = (150, 152, 168)
BADGE_TRANSPARENT = (58, 160, 120)
BADGE_OPAQUE = (110, 92, 190)
CATEGORY_COLOURS = {"classic": (214, 160, 60), "retro": (220, 90, 140), "modern": (80, 160, 230)}
FONT_CANDIDATES = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
]
FONT_BOLD_CANDIDATES = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
]
TIME_IN_NAME = re.compile(r"t(\d+(?:\.\d+)?)")


@dataclass
class Frame:
    path: Path
    time: float | None


@dataclass
class PresetStrip:
    id: str
    name: str
    category: str = "?"
    transparent: bool | None = None
    cost: str = ""
    frames: list[Frame] = field(default_factory=list)


def load_font(size: int, bold: bool = False) -> ImageFont.ImageFont | ImageFont.FreeTypeFont:
    for candidate in FONT_BOLD_CANDIDATES if bold else FONT_CANDIDATES:
        if Path(candidate).exists():
            return ImageFont.truetype(candidate, size)
    try:
        return ImageFont.load_default(size=size)
    except TypeError:  # Pillow < 10.1
        return ImageFont.load_default()


def frame_time(path: Path, meta_times: dict[str, float]) -> float | None:
    if path.name in meta_times:
        return meta_times[path.name]
    match = TIME_IN_NAME.search(path.stem)
    return float(match.group(1)) if match else None


def read_manifest(presets_dir: Path | None, preset_id: str) -> dict:
    if presets_dir is None:
        return {}
    manifest = presets_dir / preset_id / "preset.toml"
    if not manifest.is_file():
        return {}
    try:
        with manifest.open("rb") as f:
            return tomllib.load(f)
    except (OSError, tomllib.TOMLDecodeError) as e:
        print(f"warning: {manifest}: {e}", file=sys.stderr)
        return {}


def collect(root: Path, presets_dir: Path | None, max_frames: int) -> list[PresetStrip]:
    """One strip per preset sub-directory containing PNG frames."""
    strips: list[PresetStrip] = []
    for d in sorted(p for p in root.iterdir() if p.is_dir()):
        pngs = sorted(d.glob("*.png"))
        if not pngs:
            continue
        meta: dict = {}
        meta_file = d / "render.json"
        if meta_file.is_file():
            try:
                meta = json.loads(meta_file.read_text())
            except (OSError, json.JSONDecodeError) as e:
                print(f"warning: {meta_file}: {e}", file=sys.stderr)
        manifest = read_manifest(presets_dir, d.name)
        meta_times = {f["file"]: f["time"] for f in meta.get("frames", []) if "file" in f and "time" in f}
        frames = [Frame(p, frame_time(p, meta_times)) for p in pngs]
        frames.sort(key=lambda f: (f.time is None, f.time or 0.0, f.path.name))
        if len(frames) > max_frames:
            # Evenly spaced subset, always keeping the first and last frame.
            step = (len(frames) - 1) / (max_frames - 1) if max_frames > 1 else 0
            frames = [frames[round(i * step)] for i in range(max_frames)]
        transparent = meta.get("transparent", manifest.get("transparent"))
        strips.append(
            PresetStrip(
                id=meta.get("id", d.name),
                name=meta.get("name", manifest.get("name", d.name)),
                category=str(meta.get("category", manifest.get("category", "?"))),
                transparent=None if transparent is None else bool(transparent),
                cost=str(meta.get("cost", manifest.get("cost", ""))),
                frames=frames,
            )
        )
    order = {"classic": 0, "retro": 1, "modern": 2}
    strips.sort(key=lambda s: (order.get(s.category, 3), s.id))
    return strips


def section_name(sections: list[dict], t: float | None) -> str:
    if t is None:
        return ""
    for s in sections:
        if s.get("start", 0.0) <= t < s.get("end", 0.0):
            return str(s.get("name", ""))
    return ""


def checkerboard(size: tuple[int, int], cell: int = 12) -> Image.Image:
    img = Image.new("RGB", size, (92, 92, 100))
    draw = ImageDraw.Draw(img)
    for y in range(0, size[1], cell):
        for x in range((y // cell) % 2 * cell, size[0], cell * 2):
            draw.rectangle([x, y, x + cell - 1, y + cell - 1], fill=(132, 132, 142))
    return img


def thumbnail(frame: Path, width: int, transparent: bool | None) -> Image.Image:
    img = Image.open(frame).convert("RGBA")
    height = max(1, round(img.height * width / img.width))
    img = img.resize((width, height), Image.Resampling.LANCZOS)
    has_alpha = img.getextrema()[3][0] < 255
    if transparent or (transparent is None and has_alpha):
        base = checkerboard(img.size).convert("RGBA")
        base.alpha_composite(img)
        return base.convert("RGB")
    return img.convert("RGB")


def badge(draw: ImageDraw.ImageDraw, xy: tuple[int, int], text: str, colour, font) -> int:
    """Draw a rounded label; return its width."""
    x, y = xy
    left, top, right, bottom = draw.textbbox((0, 0), text, font=font)
    w, h = right - left + 14, bottom - top + 8
    draw.rounded_rectangle([x, y, x + w, y + h], radius=h // 2, fill=colour)
    draw.text((x + 7, y + 4 - top), text, font=font, fill=(255, 255, 255))
    return w


def render_page(strips: list[PresetStrip], args: argparse.Namespace, sections: list[dict], title: str) -> Image.Image:
    f_title = load_font(28, bold=True)
    f_name = load_font(20, bold=True)
    f_small = load_font(14)
    f_badge = load_font(12, bold=True)
    pad, label_w, caption_h, header_h = 16, 250, 22, 64
    thumb_w = args.thumb_width
    # Row height from the tallest thumbnail aspect in this page.
    aspect = 9 / 16
    for s in strips:
        if s.frames:
            with Image.open(s.frames[0].path) as im:
                aspect = max(aspect, im.height / im.width)
    thumb_h = round(thumb_w * aspect)
    row_h = thumb_h + caption_h + pad
    cols = max(len(s.frames) for s in strips)
    width = pad + label_w + cols * (thumb_w + pad)
    height = header_h + len(strips) * row_h + pad
    sheet = Image.new("RGB", (width, height), BACKGROUND)
    draw = ImageDraw.Draw(sheet)
    draw.text((pad, 16), title, font=f_title, fill=TEXT)

    for r, strip in enumerate(strips):
        y = header_h + r * row_h
        draw.rounded_rectangle([pad, y, pad + label_w - pad, y + thumb_h], radius=10, fill=PANEL)
        tx, ty = pad + 12, y + 12
        draw.text((tx, ty), strip.name, font=f_name, fill=TEXT)
        draw.text((tx, ty + 28), strip.id, font=f_small, fill=MUTED)
        bx = tx
        bx += badge(draw, (bx, ty + 54), strip.category, CATEGORY_COLOURS.get(strip.category, MUTED), f_badge) + 6
        if strip.transparent is not None:
            label, colour = ("transparent", BADGE_TRANSPARENT) if strip.transparent else ("opaque", BADGE_OPAQUE)
            badge(draw, (bx, ty + 54), label, colour, f_badge)
        if strip.cost:
            draw.text((tx, ty + 84), f"cost: {strip.cost}", font=f_small, fill=MUTED)
        for c, frame in enumerate(strip.frames):
            x = pad + label_w + c * (thumb_w + pad)
            try:
                thumb = thumbnail(frame.path, thumb_w, strip.transparent)
            except OSError as e:
                print(f"warning: {frame.path}: {e}", file=sys.stderr)
                continue
            sheet.paste(thumb, (x, y))
            caption = "" if frame.time is None else f"{frame.time:g} s"
            section = section_name(sections, frame.time)
            if section:
                caption += f"  ·  {section}"
            draw.text((x + 2, y + thumb.height + 4), caption or frame.path.name, font=f_small, fill=MUTED)
    return sheet


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("frames", type=Path, help="directory with one sub-directory of PNG frames per preset")
    parser.add_argument("--out", type=Path, default=Path("review.png"), help="output PNG (default: review.png)")
    parser.add_argument("--markers", type=Path, help="test-song JSON with section markers, to caption times")
    parser.add_argument("--presets-dir", type=Path, default=Path("presets"),
                        help="preset sources for metadata fallback (default: presets)")
    parser.add_argument("--thumb-width", type=int, default=320, help="width of each frame (default: 320)")
    parser.add_argument("--max-frames", type=int, default=8, help="frames per preset, evenly sampled (default: 8)")
    parser.add_argument("--rows-per-page", type=int, default=16, help="presets per page (default: 16)")
    parser.add_argument("--title", default="Sonolux preset review", help="sheet title")
    args = parser.parse_args(argv)

    if not args.frames.is_dir():
        parser.error(f"{args.frames} is not a directory")
    if args.thumb_width < 32 or args.max_frames < 1 or args.rows_per_page < 1:
        parser.error("--thumb-width >= 32, --max-frames >= 1 and --rows-per-page >= 1 are required")
    sections: list[dict] = []
    if args.markers:
        try:
            sections = json.loads(args.markers.read_text()).get("sections", [])
        except (OSError, json.JSONDecodeError) as e:
            print(f"warning: {args.markers}: {e}", file=sys.stderr)
    presets_dir = args.presets_dir if args.presets_dir.is_dir() else None
    strips = collect(args.frames, presets_dir, args.max_frames)
    if not strips:
        print(f"error: no preset sub-directories with PNG frames in {args.frames}", file=sys.stderr)
        return 1

    pages = [strips[i:i + args.rows_per_page] for i in range(0, len(strips), args.rows_per_page)]
    args.out.parent.mkdir(parents=True, exist_ok=True)
    for n, page in enumerate(pages, start=1):
        title = args.title if len(pages) == 1 else f"{args.title} ({n}/{len(pages)})"
        out = args.out if len(pages) == 1 else args.out.with_name(f"{args.out.stem}-{n}{args.out.suffix}")
        render_page(page, args, sections, title).save(out, optimize=True)
        print(f"wrote {out} ({len(page)} presets)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
