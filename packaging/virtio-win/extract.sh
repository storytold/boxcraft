#!/usr/bin/env bash
# Build the virtio-win folder a BoxCraft package carries: the Windows 10 and 11 drivers for x64 and
# Arm64 from the Fedora Project's virtio-win disc, without their debug symbols, its guest tools
# installers and its licence. Exactly the files MANIFEST lists, each checked against its SHA-256.
# Guided Windows setup makes a driver disc from this folder; without it, it downloads the whole disc.
#
# Usage: packaging/virtio-win/extract.sh DEST [ISO]
#   DEST  folder that receives virtio-win/ (it must not exist yet)
#   ISO   the pinned virtio-win ISO. Without it, it is downloaded once into $CARGO_TARGET_DIR/virtio-win.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
MANIFEST="$HERE/MANIFEST"

# Keep in sync with DRIVER_DISCS in crates/io/src/catalog.rs: a test compares them.
NAME=virtio-win-0.1.302.iso
URL=https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/archive-virtio/virtio-win-0.1.302-1/virtio-win-0.1.302.iso
SHA256=303f7ae40dad495d6ae474fdc571df58958a4dbc5c37a522d80f9a203867949d

DEST="${1:?usage: extract.sh DEST [ISO]}"
ISO="${2:-}"
OUT="$DEST/virtio-win"
[[ ! -e "$OUT" ]] || { echo "error: $OUT already exists" >&2; exit 1; }

sha256_of() {
  if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

if [[ -z "$ISO" ]]; then
  cache="${CARGO_TARGET_DIR:-$ROOT/target}/virtio-win"
  mkdir -p "$cache"
  ISO="$cache/$NAME"
  if [[ ! -f "$ISO" ]]; then
    echo "==> downloading $NAME from the Fedora Project"
    curl -fL --retry 3 --proto '=https' -o "$ISO.part" "$URL"
    mv "$ISO.part" "$ISO"
  fi
fi
[[ "$(sha256_of "$ISO")" == "$SHA256" ]] || { echo "error: $ISO is not the pinned $NAME" >&2; exit 1; }

WORK="$(mktemp -d)"
trap 'chmod -R u+w "$WORK" 2>/dev/null; rm -rf -- "$WORK"' EXIT
mkdir "$WORK/disc" "$WORK/out"
# The disc stores most driver files as hard links to the same file under another Windows version's
# folder, so the whole disc is unpacked (about 1.5 GB) and only the listed files are copied out.
# bsdtar (macOS tar, libarchive-tools on Linux, tar.exe on Windows) reads an ISO image directly.
if command -v bsdtar >/dev/null; then
  bsdtar -xf "$ISO" -C "$WORK/disc"
elif command -v xorriso >/dev/null; then
  xorriso -osirrox on -indev "$ISO" -extract / "$WORK/disc" >/dev/null 2>&1
else
  echo "error: extracting the driver disc needs bsdtar or xorriso" >&2
  exit 1
fi
while read -r _ path; do
  mkdir -p "$WORK/out/$(dirname "$path")"
  cp "$WORK/disc/$path" "$WORK/out/$path"
done <"$MANIFEST"

# Every listed file, unchanged, and nothing else.
(cd "$WORK/out" && while read -r sum path; do
  [[ -f "$path" && ! -L "$path" ]] || { echo "error: $path is missing from $NAME" >&2; exit 1; }
  [[ "$(sha256_of "$path")" == "$sum" ]] || { echo "error: $path does not match MANIFEST" >&2; exit 1; }
done <"$MANIFEST")
[[ "$(cd "$WORK/out" && find . -type f | wc -l | tr -d ' ')" == "$(wc -l <"$MANIFEST" | tr -d ' ')" ]] \
  || { echo "error: the extracted folder holds files MANIFEST does not list" >&2; exit 1; }
chmod -R u=rwX,go=rX "$WORK/out"
mkdir -p "$DEST"
mv "$WORK/out" "$OUT"
echo "bundled the Windows 10 and 11 VirtIO drivers ($(du -sh "$OUT" | cut -f1)) from $NAME"
