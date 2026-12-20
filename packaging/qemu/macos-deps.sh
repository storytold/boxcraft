#!/bin/sh
# Build dependencies for packaging/qemu/build.sh on macOS, from Homebrew. build.sh copies the
# libraries QEMU links into the bundle and fetches their source for the source archive.
set -eu
brew install --quiet ninja pkgconf glib pixman libslirp nettle dtc spice-protocol gnupg gnu-tar
