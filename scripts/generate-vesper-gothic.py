#!/usr/bin/env python3
"""Render Vesper Gothic's geometric PNG artwork (Python 3.11+, Pillow).

The five hand-authored SVG icons are independent and are never overwritten.
"""

from __future__ import annotations

import argparse
import tomllib
from pathlib import Path

from PIL import Image, ImageDraw

SKIN_DIR = Path(__file__).resolve().parents[1] / "assets/skins/vesper-gothic"
SCALE = 4


class Artwork:
    def __init__(self, manifest: dict, output_dir: Path) -> None:
        self.colors = manifest["colors"]
        self.metrics = manifest["metrics"]
        self.assets = manifest["assets"]
        self.output_dir = output_dir

    def color(self, token: str, alpha: int = 255) -> tuple[int, int, int, int]:
        value = self.colors[token].removeprefix("#")
        return (*tuple(int(value[i:i + 2], 16) for i in (0, 2, 4)), alpha)

    def size(self, prefix: str) -> tuple[int, int]:
        return (self.metrics[f"{prefix}_width_px"], self.metrics[f"{prefix}_height_px"])

    def save(self, image: Image.Image, slot: str) -> None:
        size = (image.width // SCALE, image.height // SCALE)
        rendered = image.convert("RGBa").resize(size, Image.Resampling.LANCZOS).convert("RGBA")
        # Lanczos rounding can leave nonzero RGB at alpha=0. Clear that padding.
        pixels = rendered.load()
        for y in range(rendered.height):
            for x in range(rendered.width):
                if pixels[x, y][3] == 0:
                    pixels[x, y] = (0, 0, 0, 0)
        destination = self.output_dir / self.assets[slot]
        destination.parent.mkdir(parents=True, exist_ok=True)
        rendered.save(destination, format="PNG", optimize=True)

    def gem(self, draw: ImageDraw.ImageDraw, cx: float, cy: float, radius: float) -> None:
        def diamond(r: float) -> list[tuple[int, int]]:
            return [point(cx, cy - r), point(cx + r * 0.68, cy),
                    point(cx, cy + r), point(cx - r * 0.68, cy)]

        draw.polygon(diamond(radius), fill=self.color("accent-crimson"),
                     outline=self.color("accent-crimson-strong"))
        draw.polygon(diamond(radius * 0.54), fill=self.color("accent-crimson-strong"))
        draw.line([point(cx - radius * 0.3, cy - radius * 0.1),
                   point(cx, cy - radius * 0.65)],
                  fill=self.color("text-primary", 210), width=SCALE)

    def frame(self, slot: str, prefix: str, *, preview: bool) -> None:
        width, height = self.size(prefix)
        image, draw = canvas(width, height)
        outer = 3 if preview else 2
        inner = 7 if preview else 6
        draw.rectangle(bounds(outer, outer, width - outer - 1, height - outer - 1),
                       outline=self.color("frame-steel"), width=2 * SCALE)
        draw.rectangle(bounds(inner, inner, width - inner - 1, height - inner - 1),
                       outline=self.color("border-subtle"), width=SCALE)
        # Joins and gems (including antialiasing) fit wholly inside 32 px corners.
        corners = (
            ((5, 24), (5, 5), (24, 5), (16, 16)),
            ((width - 25, 5), (width - 6, 5), (width - 6, 24), (width - 16, 16)),
            ((5, height - 25), (5, height - 6), (24, height - 6), (16, height - 16)),
            ((width - 25, height - 6), (width - 6, height - 6),
             (width - 6, height - 25), (width - 16, height - 16)),
        )
        for start, bend, end, center in corners:
            draw.line([point(*start), point(*bend), point(*end)],
                      fill=self.color("frame-steel"), width=SCALE)
            self.gem(draw, *center, 7 if preview else 6)
        self.save(image, slot)

    def corner_gem(self) -> None:
        width, height = self.size("corner_gem")
        image, draw = canvas(width, height)
        self.gem(draw, width / 2, height / 2, 12)
        self.save(image, "corner_gem")

    def tab(self, state: str) -> None:
        width, height = self.size("tab_button")
        image, draw = canvas(width, height)
        active, disabled = state == "active", state == "disabled"
        draw.rounded_rectangle(
            bounds(1, 1, width - 2, height - 2),
            radius=self.metrics["control_radius_px"] * SCALE,
            fill=self.color("surface", 210 if disabled else 255),
            outline=self.color("accent-crimson" if active else "border-subtle",
                               170 if disabled else 255),
            width=(2 if active else 1) * SCALE,
        )
        if active:
            draw.line([point(9, height - 5), point(width - 9, height - 5)],
                      fill=self.color("accent-crimson-strong", 210), width=SCALE)
        self.save(image, f"tab_{state}")

    def toggle(self, enabled: bool) -> None:
        width, height = self.size("toggle")
        image, draw = canvas(width, height)
        draw.rounded_rectangle(
            bounds(1, 1, width - 2, height - 2), radius=10 * SCALE,
            fill=self.color("accent-crimson" if enabled else "surface-raised"),
            outline=self.color("accent-crimson-strong" if enabled else "border-subtle"),
            width=SCALE,
        )
        cx = width - 12 if enabled else 12
        draw.ellipse(bounds(cx - 9, 3, cx + 9, height - 3),
                     fill=self.color("text-primary" if enabled else "text-secondary"))
        self.save(image, "toggle_on" if enabled else "toggle_off")

    def dropdown(self) -> None:
        width, height = self.size("dropdown")
        image, draw = canvas(width, height)
        draw.rounded_rectangle(
            bounds(1, 1, width - 2, height - 2),
            radius=self.metrics["control_radius_px"] * SCALE,
            fill=self.color("surface-raised"), outline=self.color("border-subtle"),
            width=SCALE,
        )
        draw.line([point(width - 33, 7), point(width - 33, height - 7)],
                  fill=self.color("border-subtle"), width=SCALE)
        draw.line([point(width - 22, 16), point(width - 16, 22), point(width - 10, 16)],
                  fill=self.color("text-secondary"), width=2 * SCALE, joint="curve")
        self.save(image, "dropdown")

    def divider(self) -> None:
        width, height = self.size("divider_ornament")
        image, draw = canvas(width, height)
        cx, cy = width / 2, height / 2
        draw.line([point(0, cy), point(cx - 7, cy)],
                  fill=self.color("frame-steel"), width=SCALE)
        draw.line([point(cx + 7, cy), point(width, cy)],
                  fill=self.color("frame-steel"), width=SCALE)
        draw.polygon([point(cx, 1), point(cx + 5, cy),
                      point(cx, height - 1), point(cx - 5, cy)],
                     fill=self.color("accent-crimson"),
                     outline=self.color("accent-crimson-strong"))
        self.save(image, "divider_ornament")


def point(x: float, y: float) -> tuple[int, int]:
    return (round(x * SCALE), round(y * SCALE))


def bounds(x1: float, y1: float, x2: float, y2: float) -> tuple[int, int, int, int]:
    return (*point(x1, y1), *point(x2, y2))


def canvas(width: int, height: int) -> tuple[Image.Image, ImageDraw.ImageDraw]:
    image = Image.new("RGBA", (width * SCALE, height * SCALE), (0, 0, 0, 0))
    return image, ImageDraw.Draw(image)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-dir", type=Path, default=SKIN_DIR)
    args = parser.parse_args()
    with (SKIN_DIR / "skin.toml").open("rb") as handle:
        manifest = tomllib.load(handle)
    art = Artwork(manifest, args.output_dir)
    art.frame("frame_9slice", "frame", preview=False)
    art.frame("preview_frame", "preview_frame", preview=True)
    art.corner_gem()
    for state in ("active", "unselected", "disabled"):
        art.tab(state)
    art.toggle(True)
    art.toggle(False)
    art.dropdown()
    art.divider()
    print(f"Generated 10 PNG assets in {args.output_dir}")


if __name__ == "__main__":
    main()
