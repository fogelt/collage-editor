#!/usr/bin/env python3
"""Generate the English and Swedish flag images used by the language switch.

The flags are drawn with their official geometry (the Union Jack's offset red
diagonals, the Nordic cross of the Swedish flag) on a 3:2 canvas, supersampled
and downscaled once so the edges stay crisp. They are exported at twice their
on-screen size (21 x 14 logical pixels) so they are sharp on Retina displays.

Usage:
    py tools/make_flags.py
"""

from __future__ import annotations

from pathlib import Path

from PIL import Image, ImageDraw

WIDTH = 42
HEIGHT = 28
SCALE = 16
W = WIDTH * SCALE
H = HEIGHT * SCALE

UK_BLUE = (1, 33, 105, 255)
UK_RED = (200, 16, 46, 255)
WHITE = (255, 255, 255, 255)
SE_BLUE = (0, 106, 167, 255)
SE_YELLOW = (254, 204, 2, 255)


def band(draw: ImageDraw.ImageDraw, start, end, offset: float, width: float, fill) -> None:
    """Draws a straight band from `start` to `end`, shifted sideways by
    `offset` (positive is counter-clockwise of the direction of travel)."""
    (x0, y0), (x1, y1) = start, end
    dx, dy = x1 - x0, y1 - y0
    length = (dx * dx + dy * dy) ** 0.5
    # Counter-clockwise normal in screen coordinates (y points down).
    nx, ny = dy / length, -dx / length
    a = offset - width / 2
    b = offset + width / 2
    draw.polygon(
        [
            (x0 + nx * a, y0 + ny * a),
            (x1 + nx * a, y1 + ny * a),
            (x1 + nx * b, y1 + ny * b),
            (x0 + nx * b, y0 + ny * b),
        ],
        fill=fill,
    )


def draw_uk() -> Image.Image:
    # The Union Jack is specified on a 60 x 30 grid; one unit is H / 30 here
    # (the flag is shown at 3:2, like most UI flag icons).
    unit = H / 30
    image = Image.new("RGBA", (W, H), UK_BLUE)
    draw = ImageDraw.Draw(image)
    centre = (W / 2, H / 2)
    corners = [(0, 0), (W, 0), (W, H), (0, H)]

    # White saltire, 6 units wide.
    for corner in corners:
        band(draw, centre, corner, 0, 6 * unit, WHITE)

    # Red saltire, 2 units wide, counterchanged: in every quadrant it sits on
    # the counter-clockwise side of the white band, leaving a 1-unit white
    # edge on that side and 3 units on the other. Each half is clipped to its
    # quadrant so the offset halves meet correctly at the centre.
    for corner in corners:
        layer = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        band(ImageDraw.Draw(layer), centre, corner, -1 * unit, 2 * unit, UK_RED)
        mask = Image.new("L", (W, H), 0)
        qx = 0 if corner[0] == 0 else W / 2
        qy = 0 if corner[1] == 0 else H / 2
        ImageDraw.Draw(mask).rectangle((qx, qy, qx + W / 2, qy + H / 2), fill=255)
        image.paste(layer, (0, 0), Image.composite(layer.getchannel("A"), mask, mask))

    # St George's cross: 10 units of white with 6 units of red on top.
    draw = ImageDraw.Draw(image)
    for width, fill in ((10 * unit, WHITE), (6 * unit, UK_RED)):
        draw.rectangle((W / 2 - width / 2, 0, W / 2 + width / 2, H), fill=fill)
        draw.rectangle((0, H / 2 - width / 2, W, H / 2 + width / 2), fill=fill)

    return image.resize((WIDTH, HEIGHT), Image.Resampling.LANCZOS)


def draw_sweden() -> Image.Image:
    # Official proportions: 5 + 2 + 9 across and 4 + 2 + 4 down.
    image = Image.new("RGBA", (W, H), SE_BLUE)
    draw = ImageDraw.Draw(image)
    draw.rectangle((W * 5 / 16, 0, W * 7 / 16, H), fill=SE_YELLOW)
    draw.rectangle((0, H * 4 / 10, W, H * 6 / 10), fill=SE_YELLOW)
    return image.resize((WIDTH, HEIGHT), Image.Resampling.LANCZOS)


def main() -> None:
    output = Path(__file__).resolve().parent.parent / "assets" / "flags"
    output.mkdir(parents=True, exist_ok=True)
    draw_uk().save(output / "en.png")
    draw_sweden().save(output / "sv.png")
    print(f"Wrote flags to {output}")


if __name__ == "__main__":
    main()
