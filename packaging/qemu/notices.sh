#!/usr/bin/env bash
# Write the notices of a QEMU bundle into BUNDLE/share/doc/boxcraft-qemu: the licence texts from
# the QEMU source tree, the QEMU and firmware rows of COMPONENTS (BoxCraft's licences page shows
# that file), and SOURCE-OFFER. Used by build.sh and by the Flatpak manifest's QEMU module.
#
#   packaging/qemu/notices.sh QEMU_SOURCE_TREE BUNDLE SOURCE_ARCHIVE_NAME
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=qemu.env
. "$HERE/qemu.env"
SRC=$1
BUNDLE=$2
ARCHIVE=$3
DOC="$BUNDLE/share/doc/boxcraft-qemu"
DATA="$BUNDLE/share/qemu"
mkdir -p "$DOC/licenses"
touch "$DOC/COMPONENTS"
# The version SeaBIOS prints at boot, as built into the blob.
SEABIOS=$(LC_ALL=C grep -a -o -m1 'rel-[0-9][0-9.]*-[0-9]*-g[0-9a-f]*' "$DATA/bios-256k.bin" | head -n1)
# QEMU and the firmware it ships, from the same tarball. Licences as QEMU's LICENSE, pc-bios/README,
# pc-bios/edk2-licenses.txt and the roms/ source trees state them.
{
  printf '# name\tversion\tlicence\tsource\n'
  printf 'QEMU (qemu-system-x86_64, -i386, -aarch64, qemu-img)\t%s\tGPL-2.0-only; parts GPL-2.0-or-later, LGPL-2.1-or-later, BSD-2-Clause, BSD-3-Clause, MIT\tqemu-%s.tar.xz, in the source archive\n' "$QEMU_VERSION" "$QEMU_VERSION"
  printf 'QEMU option ROMs (kvmvapic, linuxboot, linuxboot_dma, multiboot, multiboot_dma, pvh)\t%s\tGPL-2.0-or-later\tpc-bios/optionrom in the QEMU tarball\n' "$QEMU_VERSION"
  printf 'QEMU keymaps\t%s\tGPL-2.0-or-later\tpc-bios/keymaps in the QEMU tarball\n' "$QEMU_VERSION"
  printf 'SeaBIOS (bios.bin, bios-256k.bin)\t%s\tLGPL-3.0-only\troms/seabios in the QEMU tarball\n' "$SEABIOS"
  printf 'SeaVGABIOS (vgabios.bin, vgabios-stdvga.bin, vgabios-virtio.bin)\t%s\tLGPL-3.0-only\troms/seabios/vgasrc in the QEMU tarball\n' "$SEABIOS"
  printf 'iPXE (efi-*.rom, pxe-*.rom for e1000, e1000e, rtl8139, virtio)\tas shipped in QEMU %s\tGPL-2.0-or-later AND UBDL\troms/ipxe in the QEMU tarball\n' "$QEMU_VERSION"
  printf 'EDK II (edk2-x86_64-code.fd, edk2-i386-vars.fd, edk2-aarch64-code.fd, edk2-arm-vars.fd)\t%s\tBSD-2-Clause-Patent; OpenSSL and other parts it includes under the licences in licenses/edk2-*\troms/edk2 in the QEMU tarball\n' "$(sed -n 's/^EDK2_STABLE = //p' "$SRC/roms/edk2-version")"
} >>"$DOC/COMPONENTS"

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
sed -e "s|@ARCHIVE@|$ARCHIVE|g" -e "s|@QEMU_VERSION@|$QEMU_VERSION|g" "$HERE/SOURCE-OFFER.in" >"$DOC/SOURCE-OFFER"
