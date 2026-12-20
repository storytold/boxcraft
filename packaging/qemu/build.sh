#!/usr/bin/env bash
# Build BoxCraft's QEMU bundle for this host from the pinned upstream release (qemu.env).
#
#   packaging/qemu/build.sh OUT
#
# Writes, under OUT:
#   qemu/                                         the bundle, laid out as BoxCraft looks for it:
#                                                 bin/, share/qemu/ (data, firmware, descriptors),
#                                                 lib/ on Linux, and share/doc/boxcraft-qemu/
#                                                 (licences, SOURCE-OFFER, CONFIGURE, LIBRARIES)
#   boxcraft-qemu-VER-rREV-OS-ARCH.tar.xz         that folder as one archive
#   boxcraft-qemu-VER-rREV-OS-ARCH-source.tar     its corresponding source: the upstream tarball and
#                                                 signature, these scripts, the configure line and
#                                                 the source of every library copied into the bundle.
#                                                 A release must publish it beside the binaries.
#   SHA256SUMS
#
# It never installs anything into the app or the system. Where to run it:
#   Linux    Ubuntu 22.04 (CI) after linux-deps.sh, or in a container:
#            podman run --rm -v "$PWD:/src:ro" -v "$OUT:/out" ubuntu:22.04 \
#              sh -c '/src/packaging/qemu/linux-deps.sh && /src/packaging/qemu/build.sh /out'
#   macOS    with Homebrew, after macos-deps.sh
#   Windows  in an MSYS2 UCRT64 shell, after windows-deps.sh
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=qemu.env
. "$HERE/qemu.env"
[[ $# -eq 1 ]] || { sed -n '2,23p' "$0"; exit 2; }
mkdir -p "$1"
OUT=$(cd "$1" && pwd)
WORK="$OUT/work"
BUNDLE="$OUT/qemu"
case "$(uname -s)" in
  Linux) OS=linux ;;
  Darwin) OS=macos ;;
  MINGW* | MSYS*) OS=windows ;;
  *) echo "unsupported host $(uname -s)" >&2; exit 2 ;;
esac
ARCH=$(uname -m)
[[ "$ARCH" == arm64 ]] && ARCH=aarch64
NAME="boxcraft-qemu-$QEMU_VERSION-r$BUNDLE_REVISION"
EXE=
[[ "$OS" == windows ]] && EXE=.exe
sha256() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }
ncpu() { getconf _NPROCESSORS_ONLN 2>/dev/null || sysctl -n hw.ncpu; }

# ---- fetch and verify ------------------------------------------------------------------------
mkdir -p "$WORK/dl"
TARBALL="$WORK/dl/qemu-$QEMU_VERSION.tar.xz"
for suffix in "" .sig; do
  if [[ ! -s "$TARBALL$suffix" ]]; then
    curl --proto '=https' -fsSL -o "$TARBALL$suffix.part" "$QEMU_URL$suffix"
    mv "$TARBALL$suffix.part" "$TARBALL$suffix"
  fi
done
(cd "$WORK/dl" && printf '%s  %s\n' "$QEMU_SHA256" "qemu-$QEMU_VERSION.tar.xz" | sha256 -c -)
GNUPGHOME=$(mktemp -d)
export GNUPGHOME
gpg --batch --quiet --import "$HERE/release-key.asc"
STATUS=$(gpg --batch --status-fd 1 --verify "$TARBALL.sig" "$TARBALL" 2>/dev/null || true)
grep -q "^\[GNUPG:\] VALIDSIG $QEMU_SIGNER " <<<"$STATUS" \
  || { echo "error: $TARBALL is not signed by $QEMU_SIGNER" >&2; exit 1; }
rm -rf "$GNUPGHOME"
unset GNUPGHOME
echo "==> qemu-$QEMU_VERSION.tar.xz: SHA-256 and signature by $QEMU_SIGNER verified"

rm -rf "$WORK/src" "$WORK/stage" "$WORK/source" "$WORK/lib-sources" "$BUNDLE"
mkdir -p "$WORK/src"
# MSYS2 copies a symbolic link's target, which may not be unpacked yet; a .lnk file always works.
MSYS=winsymlinks:lnk tar -C "$WORK/src" -xJf "$TARBALL"
SRC="$WORK/src/qemu-$QEMU_VERSION"
# Archives carry the release's own date, not the build's.
SOURCE_DATE_EPOCH=$(date -r "$SRC/VERSION" +%s)
export SOURCE_DATE_EPOCH

# ---- configure: only what BoxCraft uses --------------------------------------------------------
# Three system targets, TCG everywhere and the host's accelerator, VNC (BoxCraft's console),
# slirp user networking, the disk formats BoxCraft reads and writes, nettle for LUKS, and no
# window front end of any kind: with no GTK, SDL, Cocoa, D-Bus display or curses, QEMU cannot
# open a window.
# shellcheck disable=SC2054 # the commas belong to QEMU's target list
OPTIONS=(
  --prefix=/boxcraft-qemu
  --target-list=x86_64-softmmu,i386-softmmu,aarch64-softmmu
  --without-default-features
  --enable-system --disable-user --enable-tools --enable-tcg
  --enable-vnc --enable-pixman --enable-slirp --enable-fdt=system
  --enable-vdi --enable-vmdk --enable-vhdx --enable-vpc
  --enable-nettle --enable-spice-protocol
  --disable-gtk --disable-sdl --disable-cocoa --disable-dbus-display --disable-curses
  --disable-opengl --disable-spice --disable-vnc-sasl --disable-vnc-jpeg
  --disable-docs --disable-guest-agent --disable-download --disable-werror
  "--with-pkgversion=BoxCraft bundle r$BUNDLE_REVISION"
)
case "$OS" in
  # Modules keep libpulse and libusb out of the main binaries: only sound and USB passthrough load them.
  linux) OPTIONS+=(--libdir=lib --enable-kvm --enable-tpm --enable-virtfs --enable-attr --enable-modules --enable-pa --audio-drv-list=pa --enable-libusb) ;;
  # Homebrew's libfdt has no pkg-config file, and its prefix is not on the compiler's default paths.
  macos) OPTIONS+=(--enable-hvf --enable-coreaudio --audio-drv-list=coreaudio "--extra-cflags=-I$(brew --prefix)/include" "--extra-ldflags=-L$(brew --prefix)/lib") ;;
  windows) OPTIONS+=(--enable-whpx --bindir=bin --datadir=share --with-suffix=qemu) ;;
esac
# QEMU's configure needs setuptools and wheel beside its Python. Homebrew's Python has neither, so
# they go into a private virtual environment, at pinned versions, for the build only.
if ! python3 -c 'import setuptools, wheel' 2>/dev/null; then
  python3 -m venv "$WORK/python"
  "$WORK/python/bin/pip" install --quiet 'setuptools==80.9.0' 'wheel==0.45.1'
  PATH="$WORK/python/bin:$PATH"
fi
mkdir -p "$SRC/build"
(cd "$SRC/build" && ../configure "${OPTIONS[@]}")
make -C "$SRC/build" -j"$(ncpu)"
make -C "$SRC/build" install DESTDIR="$WORK/stage"
# MSYS2 turns the prefix into a Windows path, which DESTDIR keeps below the drive letter.
INSTALLED=$(find "$WORK/stage" -type d -name boxcraft-qemu -prune | head -n1)
mkdir -p "$BUNDLE"
cp -R "$INSTALLED/." "$BUNDLE/"

# ---- keep only what BoxCraft runs and the firmware its machines load ---------------------------
KEEP_BIN=(qemu-system-x86_64 qemu-system-i386 qemu-system-aarch64 qemu-img)
for file in "$BUNDLE"/bin/*; do
  base=$(basename "$file" "$EXE")
  [[ " ${KEEP_BIN[*]} " == *" $base "* ]] || [[ "$file" == *.dll ]] || rm -rf "$file"
done
DATA="$BUNDLE/share/qemu"
KEEP_DATA=(
  bios.bin bios-256k.bin vgabios.bin vgabios-stdvga.bin vgabios-virtio.bin
  kvmvapic.bin linuxboot.bin linuxboot_dma.bin multiboot.bin multiboot_dma.bin pvh.bin
  efi-e1000.rom efi-e1000e.rom efi-rtl8139.rom efi-virtio.rom
  pxe-e1000.rom pxe-rtl8139.rom pxe-virtio.rom
  edk2-x86_64-code.fd edk2-i386-vars.fd edk2-aarch64-code.fd edk2-arm-vars.fd
  keymaps firmware
)
for file in "$DATA"/*; do
  [[ " ${KEEP_DATA[*]} " == *" $(basename "$file") "* ]] || rm -rf "$file"
done
# BoxCraft configures no Secure Boot and runs no other architecture.
for file in "$DATA"/firmware/*; do
  case "$(basename "$file")" in 60-edk2-x86_64.json | 60-edk2-aarch64.json) ;; *) rm -f "$file" ;; esac
done
rm -rf "${BUNDLE:?}/share/applications" "${BUNDLE:?}/share/icons" "${BUNDLE:?}/include" "${BUNDLE:?}/libexec" "${BUNDLE:?}/var"
# Debug symbols are most of the size; the source archive is what reproduces the binaries.
case "$OS" in
  macos) strip -x "$BUNDLE"/bin/* ;;
  *) strip --strip-unneeded "$BUNDLE"/bin/*"$EXE" ;;
esac
if [[ -d "$BUNDLE/lib/qemu" ]]; then strip --strip-unneeded "$BUNDLE"/lib/qemu/*; fi
for file in "${KEEP_BIN[@]}"; do
  [[ -f "$BUNDLE/bin/$file$EXE" ]] || { echo "error: the build did not produce $file$EXE" >&2; exit 1; }
done

# ---- libraries that travel with the binaries ---------------------------------------------------
DOC="$BUNDLE/share/doc/boxcraft-qemu"
mkdir -p "$DOC/licenses" "$WORK/lib-sources"
: >"$DOC/LIBRARIES"
: >"$DOC/COMPONENTS"
"$HERE/notices.sh" "$SRC" "$BUNDLE" "$NAME-$OS-$ARCH-source.tar"
# shellcheck source=libraries.sh
. "$HERE/libraries.sh"
bundle_libraries

# ---- licences, configure line, build facts and the source offer --------------------------------
printf '%q ' ../configure "${OPTIONS[@]}" >"$DOC/CONFIGURE"
echo >>"$DOC/CONFIGURE"
{
  echo "QEMU $QEMU_VERSION from $QEMU_URL"
  echo "SHA-256 $QEMU_SHA256, signed by $QEMU_SIGNER"
  echo "BoxCraft bundle revision $BUNDLE_REVISION for $OS $ARCH. Unmodified: no patches applied."
  echo "Built on: $(uname -srm)"
  echo "Compiler: $(cc --version 2>/dev/null | head -n1)"
  echo "SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH"
} >"$DOC/BUILD-INFO"
"$BUNDLE/bin/qemu-system-x86_64$EXE" -display help >"$DOC/DISPLAYS"
if grep -Eiq '^(gtk|sdl|cocoa|dbus|curses|egl-headless|spice-app)$' "$DOC/DISPLAYS"; then
  echo "error: the build has a window front end:" >&2
  cat "$DOC/DISPLAYS" >&2
  exit 1
fi

# ---- archives ----------------------------------------------------------------------------------
TAR=tar
command -v gtar >/dev/null && TAR=gtar
REPRO=(--sort=name --owner=0 --group=0 --numeric-owner "--mtime=@$SOURCE_DATE_EPOCH")
[[ "$("$TAR" --version 2>/dev/null)" == *GNU* ]] || REPRO=()
SOURCE="$WORK/source/$NAME-$OS-$ARCH-source"
# Not "libraries": macOS file systems would take it for the LIBRARIES file.
mkdir -p "$SOURCE/packaging" "$SOURCE/library-sources"
cp "$TARBALL" "$TARBALL.sig" "$SOURCE/"
cp -R "$HERE" "$SOURCE/packaging/qemu"
cp "$DOC/CONFIGURE" "$DOC/BUILD-INFO" "$DOC/LIBRARIES" "$DOC/COMPONENTS" "$SOURCE/"
cp -R "$WORK/lib-sources/." "$SOURCE/library-sources/"
"$TAR" "${REPRO[@]}" -C "$WORK/source" -cf "$OUT/$NAME-$OS-$ARCH-source.tar" "$NAME-$OS-$ARCH-source"
"$TAR" "${REPRO[@]}" -C "$OUT" -cJf "$OUT/$NAME-$OS-$ARCH.tar.xz" qemu
(cd "$OUT" && sha256 "$NAME-$OS-$ARCH.tar.xz" "$NAME-$OS-$ARCH-source.tar" >SHA256SUMS && cat SHA256SUMS)
echo "==> $BUNDLE"
cat "$DOC/LIBRARIES"
