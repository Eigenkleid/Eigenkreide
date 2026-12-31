#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# image.sh <folder> <icns> <dmg>: makes a disk image with an icon and the look of its window.
set -eu
work=$(mktemp -d)
trap 'hdiutil detach -quiet "$work/volume" 2> /dev/null || true; rm -rf "$work"' EXIT
cp "$2" "$1/.VolumeIcon.icns"
mkdir -p "$1/.background"
here=$(dirname "$0")
# The picture has a second size for screens with a high resolution.
sips -s format tiff "$here/background.svg" --out "$work/one.tiff" > /dev/null
sed 's/width="640" height="400">/width="1280" height="800">/' "$here/background.svg" > "$work/two.svg"
sips -s format tiff "$work/two.svg" --out "$work/two.tiff" > /dev/null
sips -s dpiWidth 144 -s dpiHeight 144 "$work/two.tiff" > /dev/null
tiffutil -cat "$work/one.tiff" "$work/two.tiff" -out "$1/.background/background.tiff" 2> /dev/null
hdiutil create -quiet -volname EigenKreide -srcfolder "$1" -format UDRW "$work/image.dmg"
mkdir "$work/volume"
hdiutil attach -quiet -nobrowse -mountpoint "$work/volume" "$work/image.dmg"
# The flag for an icon of its own, 0x0400, in the information for the Finder.
xattr -wx com.apple.FinderInfo 0000000000000000040000000000000000000000000000000000000000000000 "$work/volume"
"$here/window.py" "$work/volume"
hdiutil detach -quiet "$work/volume"
hdiutil convert -quiet -ov "$work/image.dmg" -format UDZO -o "$3"
