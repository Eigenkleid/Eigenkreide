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
find "$app/Contents" -depth -type f ! -path "*/_CodeSignature/*" | while IFS= read -r f; do
  if [ "$f" != "$app/Contents/MacOS/eigenkreide" ] && file -b "$f" | grep -q Mach-O; then
    codesign --force --sign "$identity" "$@" "$f"
  fi
done
if [ "$identity" != - ]; then
  set -- "$@" --entitlements "$(dirname "$0")/entitlements.plist"
fi
codesign --force --sign "$identity" "$@" "$app"
codesign --verify --strict --verbose=2 "$app"
