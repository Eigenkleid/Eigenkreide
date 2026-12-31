#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# notarize.sh <profile> <dmg>: sends the image to Apple, attaches the ticket and checks the result.
set -eu
profile=$1 image=$2
if ! codesign -dvv "$image" 2>&1 | grep -q '^Authority=Developer ID Application'; then
  echo "$image has no signature of a Developer ID Application certificate; Apple refuses it." >&2
  exit 1
fi
code=0
answer=$(xcrun notarytool submit "$image" --wait --keychain-profile "$profile" --output-format json) || code=$?
printf '%s\n' "$answer"
value() { printf '%s' "$answer" | plutil -extract "$1" raw -o - - 2>/dev/null; }
# The exit code of notarytool can be 0 for a refused image.
status=$(value status) || status=
if [ "$status" != Accepted ]; then
  echo "The notarization failed: ${status:-no answer} (code $code)" >&2
  if id=$(value id); then
    xcrun notarytool log "$id" --keychain-profile "$profile" >&2
  fi
  exit 1
fi
xcrun stapler staple "$image"
xcrun stapler validate "$image"
codesign --verify --strict --verbose=2 "$image"
spctl --assess --type open --context context:primary-signature -v "$image"
