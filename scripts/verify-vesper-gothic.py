#!/usr/bin/env python3
"""Validate the documented Vesper Gothic skin contract (Python 3.11+, Pillow)."""

from __future__ import annotations

import argparse
import json
import re
import tomllib
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image

REPO = Path(__file__).resolve().parents[1]
SKIN_DIR = REPO / "assets/skins/vesper-gothic"
SVG_NAMESPACE = "{http://www.w3.org/2000/svg}"
PNG_SIZES = {
    "frame_9slice": (256, 256),
    "corner_gem": (32, 32),
    "preview_frame": (320, 180),
    "tab_active": (112, 64),
    "tab_unselected": (112, 64),
    "tab_disabled": (112, 64),
    "toggle_on": (44, 24),
    "toggle_off": (44, 24),
    "dropdown": (240, 40),
    "divider_ornament": (96, 12),
}
ICON_SLOTS = {
    "capture_icon", "audio_icon", "encoder_icon", "replay_buffer_icon", "gallery_icon",
}
DIMENSION_METRICS = {
    "frame": (256, 256), "preview_frame": (320, 180), "corner_gem": (32, 32),
    "tab_button": (112, 64), "toggle": (44, 24), "dropdown": (240, 40),
    "divider_ornament": (96, 12), "icon_render": (24, 24),
}
TOKEN_METRICS = {
    "base_spacing_px": 4,
    "space_1_px": 4, "space_2_px": 8, "space_3_px": 12,
    "space_4_px": 16, "space_6_px": 24, "space_8_px": 32,
    "title_font_size_px": 24, "section_font_size_px": 16,
    "body_font_size_px": 14, "supporting_font_size_px": 12,
    "control_radius_px": 4, "row_radius_px": 8, "preview_radius_px": 12,
    "separator_width_px": 1, "interactive_outline_width_px": 2,
}
SVG_ATTRIBUTES = {
    "aria-labelledby", "cx", "cy", "d", "fill", "height", "id", "r",
    "role", "rx", "stroke", "stroke-linecap", "stroke-linejoin",
    "stroke-width", "viewBox", "width", "x", "y",
}


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def verify_manifest(manifest: dict) -> None:
    require(set(manifest) == {"name", "author", "license", "schema_version",
                              "colors", "fonts", "metrics", "assets"},
            "Unexpected manifest root fields")
    for key in ("name", "author", "license"):
        require(isinstance(manifest[key], str) and bool(manifest[key].strip()),
                f"Missing manifest string: {key}")
    require(type(manifest["schema_version"]) is int and manifest["schema_version"] == 1,
            "Expected integer schema_version = 1")
    require(manifest["license"] == "GPL-3.0-or-later", "Unexpected skin license")
    for table in ("colors", "fonts", "metrics", "assets"):
        require(isinstance(manifest[table], dict), f"Expected [{table}] table")
    require(manifest["fonts"] == {"heading": "Cinzel", "body": "Roboto"},
            "Font families must match DESIGN.md")
    design = (REPO / "docs/DESIGN.md").read_text(encoding="utf-8")
    palette = dict(re.findall(r"\| `([a-z-]+)` \| `(#(?:[A-Fa-f0-9]{6}))` \|", design))
    require(len(palette) == 10 and manifest["colors"] == palette,
            "Colors must exactly match the ten documented DESIGN.md tokens")
    require(set(manifest["assets"]) == ICON_SLOTS | set(PNG_SIZES),
            "Missing or unknown asset slot")
    expected_metrics = dict(TOKEN_METRICS)
    for prefix, (width, height) in DIMENSION_METRICS.items():
        expected_metrics[f"{prefix}_width_px"] = width
        expected_metrics[f"{prefix}_height_px"] = height
    for prefix in ("frame", "preview_frame"):
        for side in ("left", "top", "right", "bottom"):
            expected_metrics[f"{prefix}_slice_{side}_px"] = 32
    require(manifest["metrics"] == expected_metrics,
            "Metrics must match the documented token/dimension/slice contract")
    require(all(type(value) is int for value in manifest["metrics"].values()),
            "Metrics must be integer pixels")


def verify_svg(path: Path, slot: str, palette: dict) -> None:
    svg = ET.parse(path).getroot()
    require(svg.tag == f"{SVG_NAMESPACE}svg", f"{path}: invalid SVG root/namespace")
    require(svg.get("width") == "24" and svg.get("height") == "24"
            and svg.get("viewBox") == "0 0 24 24", f"{path}: expected 24x24 SVG/viewBox")
    title = svg.find(f"{SVG_NAMESPACE}title")
    require(title is not None, f"{path}: missing icon title")
    require(svg.get("role") == "img" and svg.get("aria-labelledby") == title.get("id"),
            f"{path}: title must label the image")
    allowed_tags = {"svg", "title", "g", "path", "rect", "circle"}
    for node in svg.iter():
        require(node.tag in {f"{SVG_NAMESPACE}{name}" for name in allowed_tags},
                f"{path}: unsupported/external SVG element {node.tag}")
        for attribute, value in node.attrib.items():
            require(attribute in SVG_ATTRIBUTES,
                    f"{path}: unsupported SVG attribute {attribute}")
            if attribute in {"fill", "stroke"}:
                require(value == "none" or value in palette.values(),
                        f"{path}: color is not a documented token: {value}")
                if slot in {"encoder_icon", "replay_buffer_icon", "gallery_icon"}:
                    require(value in {"none", palette["text-disabled"]},
                            f"{path}: disabled icon must use text-disabled")


def verify_frame(image: Image.Image, path: Path) -> None:
    width, height = image.size
    alpha = image.getchannel("A")
    require(alpha.crop((32, 32, width - 32, height - 32)).getbbox() is None,
            f"{path}: frame center must be completely transparent")
    # Adjacent strips at each join must be byte-identical, preventing a clipped
    # ornament or a line from jumping/disappearing at the 32 px slice boundary.
    for x in (32, width - 32):
        require(image.crop((x - 1, 0, x, 32)).tobytes()
                == image.crop((x, 0, x + 1, 32)).tobytes(),
                f"{path}: discontinuous top seam at x={x}")
        require(image.crop((x - 1, height - 32, x, height)).tobytes()
                == image.crop((x, height - 32, x + 1, height)).tobytes(),
                f"{path}: discontinuous bottom seam at x={x}")
    for y in (32, height - 32):
        require(image.crop((0, y - 1, 32, y)).tobytes()
                == image.crop((0, y, 32, y + 1)).tobytes(),
                f"{path}: discontinuous left seam at y={y}")
        require(image.crop((width - 32, y - 1, width, y)).tobytes()
                == image.crop((width - 32, y, width, y + 1)).tobytes(),
                f"{path}: discontinuous right seam at y={y}")
    for box in ((0, 0, 32, 32), (width - 32, 0, width, 32),
                (0, height - 32, 32, height),
                (width - 32, height - 32, width, height)):
        require(any(r > g * 1.5 and r > b * 1.5 and a > 100
                    for r, g, b, a in image.crop(box).get_flattened_data()),
                f"{path}: missing crimson corner gem")


def verify_png(path: Path, slot: str) -> None:
    with path.open("rb") as handle:
        require(handle.read(8) == b"\x89PNG\r\n\x1a\n", f"{path}: invalid PNG header")
    with Image.open(path) as image:
        image.verify()
    with Image.open(path) as image:
        image.load()
        require(image.format == "PNG" and image.mode == "RGBA", f"{path}: expected RGBA PNG")
        require(image.size == PNG_SIZES[slot], f"{path}: incorrect dimensions {image.size}")
        alpha_min, alpha_max = image.getchannel("A").getextrema()
        require(alpha_min == 0 and alpha_max > 0, f"{path}: missing transparency or artwork")
        require(all(pixel[:3] == (0, 0, 0) for pixel in image.get_flattened_data() if pixel[3] == 0),
                f"{path}: nonzero RGB in fully transparent padding")
        require(all(image.getpixel(pos) == (0, 0, 0, 0) for pos in (
            (0, 0), (image.width - 1, 0), (0, image.height - 1),
            (image.width - 1, image.height - 1))), f"{path}: opaque canvas corners")
        if slot in {"frame_9slice", "preview_frame"}:
            verify_frame(image, path)


def verify_skin(skin_dir: Path) -> list[dict]:
    skin_dir = skin_dir.resolve()
    with (skin_dir / "skin.toml").open("rb") as handle:
        manifest = tomllib.load(handle)
    verify_manifest(manifest)
    records = []
    for slot, relative in sorted(manifest["assets"].items()):
        require(isinstance(relative, str), f"{slot}: asset path must be a string")
        path = (skin_dir / relative).resolve()
        require(path.is_relative_to(skin_dir) and path.is_file(),
                f"{slot}: missing file or path outside skin directory")
        require(path.stat().st_size > 0, f"{slot}: empty asset")
        if slot in ICON_SLOTS:
            require(path.suffix == ".svg", f"{slot}: expected SVG")
            verify_svg(path, slot, manifest["colors"])
            dimensions = "24x24 (viewBox 0 0 24 24)"
        else:
            require(path.suffix == ".png", f"{slot}: expected PNG")
            verify_png(path, slot)
            width, height = PNG_SIZES[slot]
            dimensions = f"{width}x{height}"
        records.append({"file": relative, "dimensions": dimensions,
                        "bytes": path.stat().st_size})
    actual = {str(path.relative_to(skin_dir)) for path in skin_dir.rglob("*") if path.is_file()}
    require(actual == {"skin.toml", *manifest["assets"].values()},
            "Unreferenced or missing files in skin directory")
    records.append({"file": "skin.toml", "dimensions": "TOML", "bytes": (skin_dir / "skin.toml").stat().st_size})
    return sorted(records, key=lambda record: record["file"])


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--skin-dir", type=Path, default=SKIN_DIR)
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    try:
        records = verify_skin(args.skin_dir)
    except (OSError, ValueError, ET.ParseError, KeyError, TypeError) as error:
        parser.exit(1, f"Skin validation failed: {error}\n")
    if args.json:
        print(json.dumps(records, indent=2))
    else:
        for record in records:
            print(f"{record['file']}: {record['dimensions']}, {record['bytes']} bytes")
        print("PASS: manifest, 10 PNGs, 5 SVGs, exact dimensions, clean alpha, 32px frame seams")


if __name__ == "__main__":
    main()
