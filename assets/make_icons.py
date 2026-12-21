#!/usr/bin/env python3
"""Generate the application icon set.

Kept as a script rather than committed binaries so the mark can be adjusted in one place.
The design is deliberately plain: a rounded square holding three stacked bars of
decreasing width, one of them accented. It reads as "a managed stack" and, more
importantly, is still legible at 32 pixels, which rules out anything finer.

Drawn at 4x and downsampled, because Pillow has no anti-aliased shape drawing.

    python3 assets/make_icons.py
"""

from PIL import Image, ImageDraw
from pathlib import Path

# Matches --surface-raised and --text-primary from src/styles/tokens.css so the icon sits
# in the same palette as the app itself.
BACKGROUND = (23, 23, 25, 255)
BAR = (250, 250, 250, 255)
ACCENT = (94, 129, 244, 255)

SS = 4  # supersampling factor
OUT_DIR = Path(__file__).parent.parent / "src-tauri" / "icons"
# Tauri expects these exact filenames for a Linux bundle.
SIZES = {
    "32x32.png": 32,
    "128x128.png": 128,
    "128x128@2x.png": 256,
    "icon.png": 512,
}


def draw(size: int) -> Image.Image:
    s = size * SS
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    # Squircle-ish container. 22% radius is close to the corner treatment used by both
    # GNOME and macOS, so the icon looks at home in either dock.
    d.rounded_rectangle([0, 0, s - 1, s - 1], radius=int(s * 0.22), fill=BACKGROUND)

    # Three bars, centred, each narrower than the one above it.
    bar_h = int(s * 0.088)
    gap = int(s * 0.072)
    total_h = bar_h * 3 + gap * 2
    top = (s - total_h) // 2
    widths = (0.50, 0.38, 0.26)

    for i, frac in enumerate(widths):
        w = int(s * frac)
        x0 = (s - w) // 2
        y0 = top + i * (bar_h + gap)
        # The middle bar carries the accent: one point of colour, no gradient.
        colour = ACCENT if i == 1 else BAR
        d.rounded_rectangle(
            [x0, y0, x0 + w, y0 + bar_h], radius=bar_h // 2, fill=colour
        )

    return img.resize((size, size), Image.LANCZOS)


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    for name, size in SIZES.items():
        path = OUT_DIR / name
        draw(size).save(path)
        print(f"{path.relative_to(OUT_DIR.parent.parent)}  {size}x{size}")


if __name__ == "__main__":
    main()
