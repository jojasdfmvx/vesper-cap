#!/usr/bin/env python3
"""Exercise the skin verifier CLI against good assets and isolated bad fixtures."""

from __future__ import annotations

import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image

REPO = Path(__file__).resolve().parents[1]
SKIN = REPO / "assets/skins/vesper-gothic"
VERIFIER = REPO / "scripts/verify-vesper-gothic.py"


def mutate_pixel(root: Path, name: str, position: tuple, pixel: tuple) -> None:
    path = root / name
    with Image.open(path) as image:
        image.putpixel(position, pixel)
        image.save(path)


def wrong_size(root: Path) -> None:
    path = root / "toggle-on.png"
    with Image.open(path) as image:
        image.resize((45, 24)).save(path)


def wrong_slice(root: Path) -> None:
    path = root / "skin.toml"
    text = path.read_text(encoding="utf-8")
    path.write_text(text.replace("frame_slice_left_px = 32", "frame_slice_left_px = 31"),
                    encoding="utf-8")


def external_style(root: Path) -> None:
    # The verifier only parses this XML; it must never fetch the test URL.
    path = root / "icons/capture.svg"
    text = path.read_text(encoding="utf-8")
    path.write_text(text.replace('role="img"',
                                'role="img" style="fill:URL(https://example.invalid/art.svg)"'),
                    encoding="utf-8")


class SkinVerifierTests(unittest.TestCase):
    def run_verifier(self, directory: Path) -> subprocess.CompletedProcess:
        return subprocess.run(
            [sys.executable, str(VERIFIER), "--skin-dir", str(directory)],
            capture_output=True, text=True, check=False,
        )

    def test_default_skin_passes(self) -> None:
        result = self.run_verifier(SKIN)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("PASS: manifest, 10 PNGs, 5 SVGs", result.stdout)

    def test_invalid_assets_are_rejected(self) -> None:
        cases = {
            "malformed SVG": lambda root: (root / "icons/capture.svg").write_text("<svg>"),
            "empty PNG": lambda root: (root / "corner-gem.png").write_bytes(b""),
            "invalid PNG header": lambda root: (root / "dropdown.png").write_bytes(b"not a png"),
            "wrong PNG dimensions": wrong_size,
            "unclean alpha": lambda root: mutate_pixel(root, "toggle-off.png", (0, 0), (1, 2, 3, 0)),
            "broken seam": lambda root: mutate_pixel(root, "frame-9slice.png", (32, 5), (255, 255, 255, 255)),
            "opaque center": lambda root: mutate_pixel(root, "preview-frame.png", (160, 90), (11, 11, 13, 255)),
            "wrong slice": wrong_slice,
            "missing asset": lambda root: (root / "icons/gallery.svg").rename(root / "icons/gallery.missing"),
        }
        with tempfile.TemporaryDirectory(prefix="vesper-skin-tests-") as temporary:
            for index, (name, mutate) in enumerate(cases.items()):
                with self.subTest(name=name):
                    fixture = Path(temporary) / str(index)
                    shutil.copytree(SKIN, fixture)
                    mutate(fixture)
                    result = self.run_verifier(fixture)
                    self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                    self.assertIn("Skin validation failed:", result.stderr)

    def test_svg_rejects_unrecognized_style_attribute(self) -> None:
        with tempfile.TemporaryDirectory(prefix="vesper-svg-style-") as temporary:
            fixture = Path(temporary) / "skin"
            shutil.copytree(SKIN, fixture)
            external_style(fixture)
            result = self.run_verifier(fixture)
            self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
            self.assertIn("unsupported SVG attribute style", result.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=2)
