#!/bin/sh
# Regenerates assets/icon.png (the window / Dock / taskbar icon) from the SVG artwork.
# Needs Inkscape and ImageMagick (brew install inkscape imagemagick).
set -e
cd "$(dirname "$0")/.."
tmp="$(mktemp -t kingfisher_icon).png"
inkscape assets/icons/kingfisher.svg --export-type=png --export-filename="$tmp" -w 1770
# Square 1024x1024 canvas, artwork scaled to fit with a margin, background left transparent.
magick "$tmp" -background none -resize 880x880 -gravity center -extent 1024x1024 -strip assets/icon.png
rm -f "$tmp"
