#!/usr/bin/env bash
# App-owned GUI-only Nightly for macOS, compile step only (no signing material):
#
#   $DIST/boxcraft-<version>-macos-$ARCH-nightly.zip   BoxCraft Nightly.app, unsigned
#
# Usage: packaging/macos/nightly.sh --arch aarch64|x86_64
#
# Required env (nightly-common.sh): BOXCRAFT_BUILD_CHANNEL=nightly-v1, BOXCRAFT_VERSION,
# BOXCRAFT_BUILD_SHA, BOXCRAFT_BUILD_DATE, absolute CARGO_TARGET_DIR and DIST; CRAFT_FONTS_DIR optional.
# Optional runtime payload env (same as package.sh): BOXCRAFT_QEMU_BUNDLE, BOXCRAFT_VIRTIO_WIN_ISO,
# BOXCRAFT_NO_VIRTIO_WIN.
#
# Not publishable by itself: the trusted step (nightly-sign.sh) signs, notarizes and staples it. No CLI,
# DMG, document or URL types, and no stable package.sh. The bundle is not run here; the version query
# runs on the signed bundle (nightly-verify.sh).
set -euo pipefail
ARCH=
while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch) [[ $# -ge 2 ]] || { echo 'missing --arch value' >&2; exit 2; }; ARCH="$2"; shift 2 ;;
    -h|--help) sed -n '2,15p' "$0"; exit 0 ;;
    *) echo "unsupported nightly argument: $1" >&2; exit 2 ;;
  esac
done
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../nightly-common.sh
. "$HERE/../nightly-common.sh"
# shellcheck source=nightly-lib.sh
. "$HERE/nightly-lib.sh"
[[ "$(uname -s)" == Darwin && "$(uname -m)" == "$(mac_nightly_cpu "$ARCH")" ]] || {
  echo 'nightly packaging needs a native macOS runner for --arch aarch64 or x86_64' >&2
  exit 2
}
nightly_refuse_signing_env
nightly_init macos "$ARCH" "$ARCH-apple-darwin"
# Keep in sync with LSMinimumSystemVersion in Info.plist.in, crates/host/build.rs and package.sh.
export MACOSX_DEPLOYMENT_TARGET=13.0
OUTPUT="$DIST/boxcraft-$VERSION-macos-$ARCH-nightly.zip"
[[ ! -e "$OUTPUT" && ! -L "$OUTPUT" ]] || nightly_die 'refusing to replace an existing nightly archive'
nightly_compile_gui

APP="$NIGHTLY_WORK/stage/$MAC_NIGHTLY_APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/docs"
cp "$NIGHTLY_GUI" "$APP/Contents/MacOS/BoxCraft"
chmod 755 "$APP/Contents/MacOS/BoxCraft"
swift_arch="$(mac_nightly_cpu "$ARCH")"
xcrun swiftc -swift-version 5 -O -target "$swift_arch-apple-macos$MACOSX_DEPLOYMENT_TARGET" \
  -framework Virtualization -framework AppKit "$ROOT/crates/host/native/main.swift" \
  -o "$APP/Contents/MacOS/boxcraft-vz"
chmod 755 "$APP/Contents/MacOS/boxcraft-vz"
cp -R "$ROOT/crates/io/assets/osinfo-db" "$APP/Contents/Resources/"
add_qemu_bundle "$APP/Contents/Resources"
add_virtio_win "$APP/Contents/Resources"
cp "$ROOT/assets/app-icon/boxcraft-nightly.icns" "$APP/Contents/Resources/boxcraft-nightly.icns"
# Launcher admits notices under Resources/docs, not beside the icon.
nightly_copy_notices "$APP/Contents/Resources/docs"
# The private mktemp cwd is the helper authority root: stage the template inside it.
cp "$HERE/Info.plist.in" "$NIGHTLY_WORK/Info.plist.in"
(cd "$NIGHTLY_WORK" && python3 "$HERE/nightly_plist.py" --template Info.plist.in \
  --output "stage/$MAC_NIGHTLY_APP/Contents/Info.plist" --version "$VERSION" --source-commit "$BOXCRAFT_BUILD_SHA")
plutil -lint "$APP/Contents/Info.plist"
printf 'APPL????' >"$APP/Contents/PkgInfo"
mac_nightly_check_bundle "$NIGHTLY_WORK/stage" "$VERSION" "$ARCH"

# No resource forks, extended attributes or ACLs: the Launcher restores none, so nothing may depend on them.
ditto -c -k --norsrc --noextattr --noacl --keepParent "$APP" "$NIGHTLY_WORK/archive.zip"
nightly_publish_archive "$NIGHTLY_WORK/archive.zip" "$OUTPUT"
