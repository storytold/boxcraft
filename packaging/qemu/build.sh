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
tar -C "$WORK/src" -xJf "$TARBALL"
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
  macos) OPTIONS+=(--enable-hvf --enable-coreaudio --audio-drv-list=coreaudio) ;;
  windows) OPTIONS+=(--enable-whpx --bindir=bin --datadir=share --with-suffix=qemu) ;;
esac
mkdir -p "$SRC/build"
(cd "$SRC/build" && ../configure "${OPTIONS[@]}")
make -C "$SRC/build" -j"$(ncpu)"
make -C "$SRC/build" install DESTDIR="$WORK/stage"
mkdir -p "$BUNDLE"
cp -R "$WORK/stage/boxcraft-qemu/." "$BUNDLE/"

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
# The version SeaBIOS prints at boot, as built into the blob.
SEABIOS=$(LC_ALL=C grep -a -o -m1 'rel-[0-9][0-9.]*-[0-9]*-g[0-9a-f]*' "$DATA/bios-256k.bin" | head -n1)
# QEMU and the firmware it ships, from the same tarball. Licences as QEMU's LICENSE, pc-bios/README,
# pc-bios/edk2-licenses.txt and the roms/ source trees state them.
{
  printf '# name\tversion\tlicence\tsource\n'
  printf 'QEMU (qemu-system-x86_64, -i386, -aarch64, qemu-img)\t%s\tGPL-2.0-only; parts GPL-2.0-or-later, LGPL-2.1-or-later, BSD-2-Clause, BSD-3-Clause, MIT\tqemu-%s.tar.xz, in the source archive\n' "$QEMU_VERSION" "$QEMU_VERSION"
  printf 'QEMU option ROMs (kvmvapic, linuxboot, linuxboot_dma, multiboot, multiboot_dma, pvh)\t%s\tGPL-2.0-or-later\tpc-bios/optionrom in the QEMU tarball\n' "$QEMU_VERSION"
  printf 'QEMU keymaps\t%s\tGPL-2.0-only\tpc-bios/keymaps in the QEMU tarball\n' "$QEMU_VERSION"
  printf 'SeaBIOS (bios.bin, bios-256k.bin)\t%s\tLGPL-3.0-only\troms/seabios in the QEMU tarball\n' "$SEABIOS"
  printf 'SeaVGABIOS (vgabios.bin, vgabios-stdvga.bin, vgabios-virtio.bin)\t%s\tLGPL-3.0-only\troms/seabios/vgasrc in the QEMU tarball\n' "$SEABIOS"
  printf 'iPXE (efi-*.rom, pxe-*.rom for e1000, e1000e, rtl8139, virtio)\tas shipped in QEMU %s\tGPL-2.0-or-later AND UBDL\troms/ipxe in the QEMU tarball\n' "$QEMU_VERSION"
  printf 'EDK II (edk2-x86_64-code.fd, edk2-i386-vars.fd, edk2-aarch64-code.fd, edk2-arm-vars.fd)\t%s\tBSD-2-Clause-Patent; bundled parts under OpenSSL Apache-2.0 and others in edk2-licenses.txt\troms/edk2 in the QEMU tarball\n' "$(sed -n 's/^EDK2_STABLE = //p' "$SRC/roms/edk2-version")"
} >>"$DOC/COMPONENTS"
# shellcheck source=libraries.sh
. "$HERE/libraries.sh"
bundle_libraries

# ---- licences, configure line, build facts and the source offer --------------------------------
cp "$SRC/COPYING" "$DOC/licenses/QEMU-COPYING"
cp "$SRC/COPYING.LIB" "$DOC/licenses/QEMU-COPYING.LIB"
cp "$SRC/LICENSE" "$DOC/licenses/QEMU-LICENSE"
cp "$SRC/pc-bios/README" "$DOC/licenses/QEMU-pc-bios-README"
cp "$SRC/pc-bios/edk2-licenses.txt" "$DOC/licenses/edk2-licenses.txt"
cp "$SRC/roms/edk2-version" "$DOC/licenses/edk2-version"
cp "$SRC/roms/seabios/COPYING.LESSER" "$DOC/licenses/SeaBIOS-COPYING.LESSER"
cp "$SRC/roms/seabios/COPYING" "$DOC/licenses/SeaBIOS-COPYING"
for file in COPYING COPYING.GPLv2 COPYING.UBDL; do cp "$SRC/roms/ipxe/$file" "$DOC/licenses/iPXE-$file"; done
# EDK II and the libraries in its tree that firmware builds can include, from the source the
# tarball carries (pc-bios/edk2-licenses.txt above is QEMU's own summary of the same).
for file in License.txt License-History.txt OvmfPkg/License.txt \
  CryptoPkg/Library/OpensslLib/openssl/LICENSE.txt CryptoPkg/Library/MbedTlsLib/mbedtls/LICENSE \
  ArmPkg/Library/ArmSoftFloatLib/berkeley-softfloat-3/COPYING.txt \
  MdeModulePkg/Library/BrotliCustomDecompressLib/brotli/LICENSE MdePkg/Library/MipiSysTLib/mipisyst/LICENSE \
  MdeModulePkg/Universal/RegularExpressionDxe/oniguruma/COPYING SecurityPkg/DeviceSecurity/SpdmLib/libspdm/LICENSE.md \
  RedfishPkg/Library/JsonLib/jansson/LICENSE; do
  cp "$SRC/roms/edk2/$file" "$DOC/licenses/edk2-$(echo "$file" | tr / _)"
done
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
sed -e "s/@NAME@/$NAME/g" -e "s/@OS@/$OS/g" -e "s/@ARCH@/$ARCH/g" -e "s/@QEMU_VERSION@/$QEMU_VERSION/g" \
  "$HERE/SOURCE-OFFER.in" >"$DOC/SOURCE-OFFER"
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
mkdir -p "$SOURCE/packaging" "$SOURCE/libraries"
cp "$TARBALL" "$TARBALL.sig" "$SOURCE/"
cp -R "$HERE" "$SOURCE/packaging/qemu"
cp "$DOC/CONFIGURE" "$DOC/BUILD-INFO" "$DOC/LIBRARIES" "$DOC/COMPONENTS" "$SOURCE/"
cp -R "$WORK/lib-sources/." "$SOURCE/libraries/"
"$TAR" "${REPRO[@]}" -C "$WORK/source" -cf "$OUT/$NAME-$OS-$ARCH-source.tar" "$NAME-$OS-$ARCH-source"
"$TAR" "${REPRO[@]}" -C "$OUT" -cJf "$OUT/$NAME-$OS-$ARCH.tar.xz" qemu
(cd "$OUT" && sha256 "$NAME-$OS-$ARCH.tar.xz" "$NAME-$OS-$ARCH-source.tar" >SHA256SUMS && cat SHA256SUMS)
echo "==> $BUNDLE"
cat "$DOC/LIBRARIES"
