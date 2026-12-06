#!/usr/bin/env python3
"""Draw the Collage Editor app icon and export PNG/ICO sizes.

A minimal near-black rounded square (macOS app-icon proportions, so it sits
correctly in the Dock) with a thin white line glyph: three photo frames in a
masonry arrangement, one of them holding a small landscape. The style matches
the stone/black tiles of the photographer's website.

It is rendered at 4x and downsampled with Lanczos so the strokes stay crisp at
taskbar and tray sizes.

Usage:
    py tools/make_icon.py
    py tools/make_icon.py --output-dir assets/icons

Requires Pillow:
    py -m pip install pillow
"""

from __future__ import annotations

import argparse
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

SCALE = 4
SIZE = 1024
CANVAS = SIZE * SCALE

# Tailwind stone-900 and white, as used on the website.
INK = (28, 25, 23, 255)
WHITE = (255, 255, 255, 255)

# Apple's icon grid: an 824 px rounded square centred on a 1024 px canvas.
TILE = 824 / 1024
TILE_RADIUS = 0.225  # fraction of the tile edge


def px(value: float) -> int:
    """Converts a fraction of the canvas into pixels at render scale."""
    return round(value * CANVAS)


def draw_icon() -> Image.Image:
    icon = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))

    inset = (1 - TILE) / 2
    tile_box = (px(inset), px(inset), px(1 - inset), px(1 - inset))

    # The faintest contact shadow keeps the tile from looking pasted on in the
    # Dock without adding visual weight.
    shadow = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle(
        (tile_box[0], tile_box[1] + px(0.008), tile_box[2], tile_box[3] + px(0.008)),
        radius=px(TILE * TILE_RADIUS),
        fill=(0, 0, 0, 70),
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(px(0.012)))
    icon = Image.alpha_composite(icon, shadow)

    draw = ImageDraw.Draw(icon)
    draw.rounded_rectangle(tile_box, radius=px(TILE * TILE_RADIUS), fill=INK)

    # Line glyph, drawn on a 24-unit grid like a lucide icon so the stroke
    # weight matches the icons on the website.
    glyph = 0.44  # glyph edge as a fraction of the canvas
    origin = (1 - glyph) / 2
    unit = glyph / 24
    stroke = px(unit * 1.25)
    corner = px(unit * 1.8)

    def box(x0: float, y0: float, x1: float, y1: float) -> tuple[int, int, int, int]:
        return (
            px(origin + x0 * unit),
            px(origin + y0 * unit),
            px(origin + x1 * unit),
            px(origin + y1 * unit),
        )

    # Masonry: one tall portrait frame on the left, two landscape frames on
    # the right.
    frames = [box(1, 1, 12.5, 23), box(15, 1, 23, 10.5), box(15, 13.5, 23, 23)]
    for frame in frames:
        draw.rounded_rectangle(frame, radius=corner, outline=WHITE, width=stroke)

    # A small landscape inside the tall frame so the glyph reads as photos.
    # It is drawn on its own layer and clipped to the frame's interior so the
    # ridge never pokes outside the frame.
    def point(x: float, y: float) -> tuple[int, int]:
        return (px(origin + x * unit), px(origin + y * unit))

    scene = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    scene_draw = ImageDraw.Draw(scene)
    scene_draw.ellipse(box(7.4, 4.8, 9.6, 7.0), outline=WHITE, width=stroke)
    scene_draw.line(
        [point(0, 18.6), point(5.2, 12.6), point(8.0, 15.6), point(9.6, 14.0), point(13.5, 18.4)],
        fill=WHITE,
        width=stroke,
        joint="curve",
    )

    clip = Image.new("L", (CANVAS, CANVAS), 0)
    tall = frames[0]
    ImageDraw.Draw(clip).rounded_rectangle(
        (tall[0] + stroke // 2, tall[1] + stroke // 2, tall[2] - stroke // 2, tall[3] - stroke // 2),
        radius=max(corner - stroke // 2, 0),
        fill=255,
    )
    icon.paste(scene, (0, 0), Image.composite(scene.getchannel("A"), clip, clip))

    return icon.resize((SIZE, SIZE), Image.Resampling.LANCZOS)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=Path(__file__).resolve().parent.parent / "assets" / "icons",
        help="Where to write the generated icons (default: assets/icons)",
    )
    args = parser.parse_args()
    args.output_dir.mkdir(parents=True, exist_ok=True)

    icon = draw_icon()

    icon.save(args.output_dir / "icon.png")
    for edge in (512, 256, 128, 64, 32):
        icon.resize((edge, edge), Image.Resampling.LANCZOS).save(
            args.output_dir / f"icon-{edge}.png"
        )

    icon.save(
        args.output_dir / "icon.ico",
        format="ICO",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )

    print(f"Wrote icons to {args.output_dir}")


if __name__ == "__main__":
    main()
