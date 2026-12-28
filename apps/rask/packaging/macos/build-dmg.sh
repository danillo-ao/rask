#!/usr/bin/env bash
# Builds target/dist/Rask-<version>.dmg (ADR-0005, ADR-0007).
# Signing and notarization run only when the variables below are set:
#   RASK_SIGN_IDENTITY  e.g. "Developer ID Application: Nome (TEAMID)"
#   RASK_NOTARY_PROFILE profile created with `xcrun notarytool store-credentials`
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(cargo pkgid | sed 's/.*[#@]//')
dist=target/dist
app=$dist/Rask.app
rm -rf "$dist" && mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

cargo build --release
cp target/release/rask "$app/Contents/MacOS/rask"
sed "s/__VERSION__/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"

# Dock/Finder icon, built from the same PNG the window uses at runtime.
iconset=$(mktemp -d)/Rask.iconset && mkdir -p "$iconset"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/app-icon.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) assets/app-icon.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Rask.icns"

if [[ -n "${RASK_SIGN_IDENTITY:-}" ]]; then
  codesign --force --options runtime --timestamp --sign "$RASK_SIGN_IDENTITY" "$app"
fi

dmg=$dist/Rask-$version.dmg
stage=$(mktemp -d)
cp -R "$app" "$stage/" && ln -s /Applications "$stage/Applications"
hdiutil create -volname "Rask" -srcfolder "$stage" -ov -format UDZO "$dmg" >/dev/null
rm -rf "$stage"

if [[ -n "${RASK_SIGN_IDENTITY:-}" ]]; then
  codesign --force --timestamp --sign "$RASK_SIGN_IDENTITY" "$dmg"
  if [[ -n "${RASK_NOTARY_PROFILE:-}" ]]; then
    xcrun notarytool submit "$dmg" --keychain-profile "$RASK_NOTARY_PROFILE" --wait
    xcrun stapler staple "$dmg"
  fi
fi
echo "$dmg"
