#!/usr/bin/env bash
# Stage the BoxCraft Nightly-only handoff for the Arch packager.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
source_tree="$1"
work="$2"
destination="$3"
basename="$4"
stage="$work/$basename"

mkdir -p "$work"
cp -RL "$source_tree" "$stage"
mkdir "$stage/bin/.boxcraft-nightly"
mv "$stage/bin/boxcraft" "$stage/bin/.boxcraft-nightly/boxcraft"
cp "$here/nightly-arch-launch.sh" "$stage/bin/boxcraft"
chmod 755 "$stage/bin/boxcraft"
tar -C "$work" -czf "$destination/$basename.tar.gz" "$basename"
echo "wrote $destination/$basename.tar.gz"
