#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# sign.sh <identity> <app>: signs the inner files first, and then the application.
set -eu
identity=$1 app=$2
if [ "$identity" = - ]; then
  # The hardened runtime is only for a real identity.
  set --
else
  set -- --options runtime --timestamp
fi
rights=$(dirname "$0")/entitlements.plist
find "$app/Contents" -depth -type f ! -path "*/_CodeSignature/*" | while IFS= read -r f; do
  if [ "$f" != "$app/Contents/MacOS/eigenkreide" ] && file -b "$f" | grep -q Mach-O; then
    # A program loads MEX files, so it needs the same rights as the application.
    if [ "$identity" != - ] && file -b "$f" | grep -q executable; then
      codesign --force --sign "$identity" "$@" --entitlements "$rights" "$f"
    else
      codesign --force --sign "$identity" "$@" "$f"
    fi
  fi
done
if [ "$identity" != - ]; then
  set -- "$@" --entitlements "$rights"
fi
codesign --force --sign "$identity" "$@" "$app"
codesign --verify --strict --verbose=2 "$app"
