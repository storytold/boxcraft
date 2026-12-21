#!/usr/bin/env bash
# Assemble an ad-hoc signed developer app for Finder and the Dock.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -s)" == Darwin ]] || { echo 'Run this on macOS.' >&2; exit 1; }
profile="${1:-debug}"
case "$profile" in debug|release) ;; *) echo 'Use debug or release.' >&2; exit 2;; esac
out="${CARGO_TARGET_DIR:-target}/$profile"
dest="$out/BoxCraft.app"
for exe in boxcraft boxcraft-cli boxcraft-vz; do
    [[ -x "$out/$exe" ]] || { echo "Missing $out/$exe; build the desktop and CLI first (the build makes the Apple helper)." >&2; exit 1; }
done
[[ ! -e "$dest" && ! -L "$dest" ]] || { echo "Move the existing $dest before bundling." >&2; exit 1; }

tmp="$(mktemp -d "$out/.boxcraft-bundle.XXXXXX")"
trap 'rm -rf -- "$tmp"' EXIT
app="$tmp/BoxCraft.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$out/boxcraft" "$out/boxcraft-cli" "$out/boxcraft-vz" "$app/Contents/MacOS/"
cp -R crates/io/assets/osinfo-db "$app/Contents/Resources/"
# Use the same icon body as the running app, with the standard Finder and Retina sizes.
iconset="$tmp/BoxCraft.iconset"
mkdir "$iconset"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/boxcraft-icon-macos.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
    retina=$((size * 2))
    sips -z "$retina" "$retina" assets/boxcraft-icon-macos.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/BoxCraft.icns"
read -r _ version <<< "$("$out/boxcraft" --version)"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>ai.storyteller.boxcraft</string>
  <key>CFBundleExecutable</key><string>boxcraft</string>
  <key>CFBundleName</key><string>BoxCraft</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>BoxCraft.icns</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
# Sign the outer app without replacing the virtualization helper's own entitlement.
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
mv "$app" "$dest"
printf '%s\n' "$dest"
