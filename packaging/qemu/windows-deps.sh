#!/bin/sh
# Build dependencies for packaging/qemu/build.sh on Windows, in an MSYS2 UCRT64 shell. build.sh
# copies the DLLs QEMU links into the bundle and fetches their MSYS2 source packages.
set -eu
P=mingw-w64-ucrt-x86_64
pacman -S --needed --noconfirm make diffutils gnupg tar xz curl \
  $P-gcc $P-binutils $P-ninja $P-pkgconf $P-python $P-python-setuptools $P-python-wheel $P-glib2 $P-pixman $P-libslirp $P-nettle $P-dtc \
  $P-spice-protocol
