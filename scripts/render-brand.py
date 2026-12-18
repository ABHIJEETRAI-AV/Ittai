#!/usr/bin/env python3
"""Render the ittai app icon master and glyph previews to PNG files.

Requires PyGObject with Rsvg (librsvg) and Cairo. Writes the hicolor layout
under assets/icons/hicolor and review renders under assets/branding/renders.
"""

import shutil
from pathlib import Path

import cairo
import gi

gi.require_version("Rsvg", "2.0")
from gi.repository import Rsvg  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BRANDING = ROOT / "assets" / "branding"
HICOLOR = ROOT / "assets" / "icons" / "hicolor"
APP_ID = "io.github.abhijeet-rai.Ittai"
SIZES = [16, 24, 32, 48, 64, 128, 256, 512]


def render_svg(svg_path: Path, out_path: Path, size: int) -> None:
    out_path.parent.mkdir(parents=True, exist_ok=True)
    handle = Rsvg.Handle.new_from_file(str(svg_path))
    viewport = Rsvg.Rectangle()
    viewport.x = 0
    viewport.y = 0
    viewport.width = size
    viewport.height = size
    surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, size, size)
    ctx = cairo.Context(surface)
    ctx.set_source_rgba(0, 0, 0, 0)
    ctx.paint()
    handle.render_document(ctx, viewport)
    surface.write_to_png(str(out_path))


def main() -> None:
    master = BRANDING / "ittai.svg"
    symbolic = BRANDING / "ittai-symbolic.svg"

    for size in SIZES:
        render_svg(master, HICOLOR / f"{size}x{size}" / "apps" / f"{APP_ID}.png", size)

    scalable = HICOLOR / "scalable" / "apps"
    scalable.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(master, scalable / f"{APP_ID}.svg")

    symbolic_dir = HICOLOR / "symbolic" / "apps"
    symbolic_dir.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(symbolic, symbolic_dir / f"{APP_ID}-symbolic.svg")

    renders = BRANDING / "renders"
    renders.mkdir(parents=True, exist_ok=True)
    for size in (16, 48, 256):
        render_svg(master, renders / f"ittai-{size}.png", size)

    print(f"rendered {len(SIZES)} PNG sizes and installed hicolor layout")


if __name__ == "__main__":
    main()
