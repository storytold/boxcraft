#!/usr/bin/env bash
# Build, sign and (optionally) notarize the macOS release artifacts:
#
#   $DIST/boxcraft-<version>-macos-<arch>.dmg          BoxCraft.app on a drag-to-Applications DMG
#
# BoxCraft.app holds boxcraft, boxcraft-cli, boxcraft-server and the Swift virtualization helper
# boxcraft-vz in Contents/MacOS, and the pinned osinfo-db snapshot in Contents/Resources, the
# layout scripts/bundle-macos.sh builds for development.
#
# Usage: packaging/macos/package.sh [--arch universal|aarch64|x86_64] [--skip-build]
#
# Signing (env):
#   MACOS_SIGN_IDENTITY   codesign identity (name or SHA-1). Default "-" = ad-hoc (local testing;
#                         Gatekeeper will reject the result on other Macs). In CI, import-cert.sh sets it.
#   MACOS_KEYCHAIN        keychain holding the identity (optional)
# Notarization (env; all three needed, and a real identity):
#   APPLE_ID, APPLE_PASSWORD (app-specific password), APPLE_TEAM_ID
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"
HERE="$ROOT/packaging/macos"

ARCH=universal
SKIP_BUILD=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch) ARCH="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    -h | --help) sed -n '2,19p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
case "$ARCH" in
  universal) TARGETS=(aarch64-apple-darwin x86_64-apple-darwin) ;;
  aarch64) TARGETS=(aarch64-apple-darwin) ;;
  x86_64) TARGETS=(x86_64-apple-darwin) ;;
  *) echo "unknown --arch $ARCH" >&2; exit 2 ;;
esac

# Keep in sync with LSMinimumSystemVersion in Info.plist.in and scripts/build-apple.sh.
export MACOSX_DEPLOYMENT_TARGET=13.0
IDENTITY="${MACOS_SIGN_IDENTITY:--}"
SHORT_VERSION="${VERSION%%-*}"
WORK="$CARGO_TARGET_DIR/macos-package"
APP="$WORK/BoxCraft.app"
DMG="$DIST/boxcraft-$VERSION-macos-$ARCH.dmg"

NOTARIZE=0
if [[ "$IDENTITY" = "-" ]]; then
  warn "macOS: ad-hoc signing (no MACOS_SIGN_IDENTITY); artifacts are not notarized"
elif [[ -n "${APPLE_ID:-}" ]] && [[ -n "${APPLE_PASSWORD:-}" ]] && [[ -n "${APPLE_TEAM_ID:-}" ]]; then
  NOTARIZE=1
else
  warn "macOS: APPLE_ID / APPLE_PASSWORD / APPLE_TEAM_ID incomplete; signed but not notarized"
fi

echo "==> BoxCraft $VERSION for macOS ($ARCH), identity: $IDENTITY, notarize: $NOTARIZE"

# ---- build -------------------------------------------------------------------------------------
if [[ "$SKIP_BUILD" = 0 ]]; then
  args=()
  for t in "${TARGETS[@]}"; do args+=(--target "$t"); done
  (cd "$ROOT" && cargo build --release --locked -p boxcraft -p boxcraft-cli -p boxcraft-server "${args[@]}")
fi

rm -rf "$WORK"
mkdir -p "$WORK/bin"
EXES=(boxcraft boxcraft-cli boxcraft-server)
for exe in "${EXES[@]}"; do
  inputs=()
  for t in "${TARGETS[@]}"; do inputs+=("$CARGO_TARGET_DIR/$t/release/$exe"); done
  lipo -create -output "$WORK/bin/$exe" "${inputs[@]}"
  lipo -info "$WORK/bin/$exe"
done
# The Swift helper, compiled as scripts/build-apple.sh does, once per architecture.
NATIVE="$ROOT/crates/host/native"
inputs=()
for t in "${TARGETS[@]}"; do
  case "$t" in aarch64-*) swift_arch=arm64 ;; *) swift_arch=x86_64 ;; esac
  xcrun swiftc -swift-version 5 -O -target "$swift_arch-apple-macos$MACOSX_DEPLOYMENT_TARGET" \
    -framework Virtualization -framework AppKit "$NATIVE/main.swift" -o "$WORK/bin/boxcraft-vz-$swift_arch"
  inputs+=("$WORK/bin/boxcraft-vz-$swift_arch")
done
lipo -create -output "$WORK/bin/boxcraft-vz" "${inputs[@]}"
lipo -info "$WORK/bin/boxcraft-vz"

# ---- signing helpers ---------------------------------------------------------------------------
sign() {
  # Hardened runtime + secure timestamp for a real identity; ad-hoc can't be timestamped.
  local ts=(--timestamp)
  [[ "$IDENTITY" = "-" ]] && ts=(--timestamp=none)
  local kc=()
  [[ -n "${MACOS_KEYCHAIN:-}" ]] && kc=(--keychain "$MACOS_KEYCHAIN")
  codesign --force --sign "$IDENTITY" ${kc[@]+"${kc[@]}"} "${ts[@]}" "$@"
}

notarize() {
  local file="$1" out id status
  echo "==> notarizing $(basename "$file") (this can take a few minutes)"
  out="$(xcrun notarytool submit "$file" --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" \
    --team-id "$APPLE_TEAM_ID" --wait --timeout 1h --output-format json)" || true
  echo "$out"
  id="$(printf '%s' "$out" | plutil -extract id raw -o - - 2>/dev/null || true)"
  status="$(printf '%s' "$out" | plutil -extract status raw -o - - 2>/dev/null || true)"
  if [[ "$status" != "Accepted" ]]; then
    if [[ -n "$id" ]]; then
      xcrun notarytool log "$id" --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID" || true
    fi
    echo "error: notarization of $(basename "$file") failed (status: ${status:-unknown})" >&2
    exit 1
  fi
}

# ---- BoxCraft.app ----------------------------------------------------------------------------
echo "==> assembling $APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
for exe in "${EXES[@]}" boxcraft-vz; do cp "$WORK/bin/$exe" "$APP/Contents/MacOS/$exe"; done
cp -R "$ROOT/crates/io/assets/osinfo-db" "$APP/Contents/Resources/"
# QEMU, when BOXCRAFT_QEMU_BUNDLE names a macOS bundle, in Contents/Resources/qemu.
add_qemu_bundle "$APP/Contents/Resources"
# The Windows 10 and 11 VirtIO drivers, in Contents/Resources/virtio-win.
add_virtio_win "$APP/Contents/Resources"
# The same icon body as the running app, at the standard Finder and Retina sizes.
ICONSET="$WORK/BoxCraft.iconset"
mkdir "$ICONSET"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$ROOT/assets/boxcraft-icon-macos.png" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) "$ROOT/assets/boxcraft-icon-macos.png" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/BoxCraft.icns"
copy_font_licences "$APP/Contents/Resources"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@SHORT_VERSION@/$SHORT_VERSION/g" \
  -e "s/@BUILD_SHA@/${BOXCRAFT_BUILD_SHA:-unknown}/g" \
  "$HERE/Info.plist.in" >"$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
printf 'APPL????' >"$APP/Contents/PkgInfo"

# Sign inside-out: nested code first, then the bundle itself (no --deep on the final signature).
# The helper alone carries the virtualization entitlement; signing the bundle last seals the
# main executable and leaves the helper's own signature in place.
sign --options runtime --entitlements "$NATIVE/apple.entitlements" "$APP/Contents/MacOS/boxcraft-vz"
# A bundled QEMU: its libraries and qemu-img with no entitlement, and only its system emulators
# with qemu.entitlements (Hypervisor.framework, and JIT for TCG under the hardened runtime).
QEMU="$APP/Contents/Resources/qemu"
if [[ -d "$QEMU" ]]; then
  for file in "$QEMU"/lib/*.dylib "$QEMU/bin/qemu-img"; do sign --options runtime "$file"; done
  for file in "$QEMU"/bin/qemu-system-*; do sign --options runtime --entitlements "$HERE/qemu.entitlements" "$file"; done
  grep -q com.apple.security.hypervisor <<<"$(codesign -d --entitlements - "$QEMU/bin/qemu-system-aarch64" 2>/dev/null)" \
    || { echo "error: the bundled qemu-system-aarch64 lacks the hypervisor entitlement" >&2; exit 1; }
fi
for exe in boxcraft-cli boxcraft-server; do
  sign --options runtime --entitlements "$HERE/entitlements.plist" "$APP/Contents/MacOS/$exe"
done
sign --options runtime --entitlements "$HERE/entitlements.plist" "$APP"
grep -q com.apple.security.virtualization <<<"$(codesign -d --entitlements - "$APP/Contents/MacOS/boxcraft-vz" 2>/dev/null)" \
  || { echo "error: boxcraft-vz lost its virtualization entitlement" >&2; exit 1; }
codesign --verify --strict --deep --verbose=2 "$APP"

if [[ "$NOTARIZE" = 1 ]]; then
  ditto -c -k --keepParent "$APP" "$WORK/BoxCraft-notarize.zip"
  notarize "$WORK/BoxCraft-notarize.zip"
  xcrun stapler staple "$APP"
  xcrun stapler validate "$APP"
  spctl --assess --type execute -vvv "$APP"
fi

# ---- DMG ---------------------------------------------------------------------------------------
echo "==> building $DMG"
STAGE="$WORK/dmg"
mkdir -p "$STAGE"
ditto "$APP" "$STAGE/BoxCraft.app"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
# `hdiutil create -srcfolder` writes the files as they are. `makehybrid -hfs` gave every file a
# com.apple.FinderInfo (a Finder location of -1,-1), which `codesign --verify --strict` rejects as
# "Finder information, or similar detritus" on the app in the image and on a copy installed from it,
# so MDM and compliance checks reported a correctly notarized app as damaged (#390). `create`
# attaches a device while it copies, which fails now and then on CI runners ("Resource busy"), so
# it gets a few tries.
# Usage: hdiutil_retry <what> <hdiutil args…>; tries five times with growing pauses.
hdiutil_retry() {
  local what="$1" attempt
  shift
  for attempt in 1 2 3 4 5; do
    if hdiutil "$@"; then
      return 0
    fi
    [[ "$attempt" = 5 ]] && { echo "hdiutil $what failed 5 times" >&2; return 1; }
    warn "hdiutil $what failed (attempt $attempt of 5); retrying in $((attempt * 10))s"
    sleep $((attempt * 10))
  done
}
hdiutil_retry create create -srcfolder "$STAGE" -volname "BoxCraft" -fs HFS+ -format UDZO -imagekey zlib-level=9 -ov "$DMG"
sign "$DMG"
codesign --verify --strict --verbose=2 "$DMG"
# The app inside the image must still pass --strict, so a makehybrid-style regression can't ship.
MOUNT="$WORK/dmg-check"
rm -rf "$MOUNT"
mkdir -p "$MOUNT"
hdiutil_retry attach attach -nobrowse -readonly -mountpoint "$MOUNT" "$DMG" >/dev/null
if ! codesign --verify --strict --deep --verbose=2 "$MOUNT/BoxCraft.app"; then
  hdiutil_retry detach detach "$MOUNT" >/dev/null || true
  exit 1
fi
hdiutil_retry detach detach "$MOUNT" >/dev/null
if [[ "$NOTARIZE" = 1 ]]; then
  notarize "$DMG"
  xcrun stapler staple "$DMG"
  xcrun stapler validate "$DMG"
  spctl --assess --type open --context context:primary-signature -vvv "$DMG"
fi

echo "==> done"
ls -lh "$DMG"
