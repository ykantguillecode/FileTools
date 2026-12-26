#!/usr/bin/env bash
# Render assets/icons/filetools.svg to the PNG sizes used by the app and the .deb.
set -euo pipefail

cd "$(dirname "$0")/.."

uv run --quiet --with cairosvg python -c '
import cairosvg
for size in (48, 128, 256, 512):
    name = "filetools.png" if size == 256 else f"filetools-{size}.png"
    cairosvg.svg2png(url="assets/icons/filetools.svg", write_to="assets/icons/" + name,
                     output_width=size, output_height=size)
'
