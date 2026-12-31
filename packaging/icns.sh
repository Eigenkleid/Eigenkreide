#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# icns.sh <png> <icns>: makes an icon file of macOS from a picture with 1024 x 1024 pixels.
set -eu
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
mkdir "$folder/icon.iconset"
for size in 16 32 128 256 512; do
  sips -z $size $size "$1" --out "$folder/icon.iconset/icon_${size}x$size.png" > /dev/null
  sips -z $((2 * size)) $((2 * size)) "$1" --out "$folder/icon.iconset/icon_${size}x$size@2x.png" > /dev/null
done
iconutil --convert icns --output "$2" "$folder/icon.iconset"
