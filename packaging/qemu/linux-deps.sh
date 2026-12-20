#!/bin/sh
# Build dependencies for packaging/qemu/build.sh on Ubuntu 22.04 (the release builders' glibc
# baseline), as root: the CI runner with sudo, or a fresh ubuntu:22.04 container. Also turns on
# the deb-src entries, so build.sh can fetch the source of each library it copies.
set -eu
SUDO=
[ "$(id -u)" = 0 ] || SUDO=sudo
export DEBIAN_FRONTEND=noninteractive
if [ -f /etc/apt/sources.list ]; then
  $SUDO sed -i 's/^# *deb-src /deb-src /' /etc/apt/sources.list
  grep -q '^deb-src ' /etc/apt/sources.list || sed -n 's/^deb /deb-src /p' /etc/apt/sources.list | $SUDO tee -a /etc/apt/sources.list >/dev/null
fi
$SUDO apt-get update -qq
$SUDO apt-get install -y -qq --no-install-recommends \
  build-essential ninja-build pkg-config python3 python3-venv python3-tomli python3-pip python3-setuptools python3-wheel bzip2 xz-utils curl ca-certificates \
  gnupg dpkg-dev patchelf flex bison \
  libglib2.0-dev libpixman-1-dev libslirp-dev zlib1g-dev nettle-dev libfdt-dev \
  libspice-protocol-dev libattr1-dev libcap-ng-dev libpulse-dev libusb-1.0-0-dev
