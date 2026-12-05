#!/bin/sh
# Renders the PNGs embedded in the binary from ../pippin.svg (the app icon)
# and tray.svg (the panel glyph). Needs ImageMagick with librsvg. Run from
# this directory after editing either.
set -eu
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

magick -background none -density 384 ../pippin.svg -resize 256x256 pippin-256.png

# The glyph comes light (for dark panels) and dark (for light panels); while
# connected its inner window is green.
light='#fcfcfc'
dark='#232629'
green='#34c759'
rm -f tray-*.png
for variant in "light $light $light" "dark $dark $dark" "light-connected $light $green" "dark-connected $dark $green"; do
    set -- $variant
    sed -e "s/GLYPH/$2/" -e "s/PIP/$3/" tray.svg > "$tmp/$1.svg"
    for size in 22 32 48 64; do
        magick -background none -density $((96 * size / 22 * 4)) "$tmp/$1.svg" -resize ${size}x${size} "tray-$1-$size.png"
    done
done
