#!/usr/bin/env bash
# Explicit hardware test for Linux x86-64. Builds a self-contained BIOS CD.
set -euo pipefail
# No preferences file of the person running this decides what a new machine gets.
export BOXCRAFT_CONFIG_DIR=
cd "$(dirname "$0")/.."
for program in as ld xorriso timeout qemu-system-x86_64; do
    command -v "$program" >/dev/null || { echo "Missing $program" >&2; exit 1; }
done
cargo build --locked -p boxcraft-cli
cli="${CARGO_TARGET_DIR:-target}/debug/boxcraft-cli"
"$cli" check
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
mkdir "$scratch/files"
as --32 scripts/boot-test.S -o "$scratch/test.o"
ld -m elf_i386 --oformat binary -Ttext 0x7c00 "$scratch/test.o" -o "$scratch/files/boot.bin"
iso="$scratch/BoxCraft,smoke.iso"
xorriso -as mkisofs -quiet -V BOXCRAFT_TEST -no-emul-boot -b boot.bin -o "$iso" "$scratch/files"
library="$scratch/lab.json"
machine=$("$cli" --library "$library" create "Smoke test" --memory-mib 256)
id=$(printf '%s\n' "$machine" | sed -n 's/.*"id":"\([^"]*\)".*/\1/p')
[[ -n "$id" ]]
# The guest powers itself down after displaying a message. A firmware loop
# never exits and fails via timeout. The comma in the path checks escaping.
# QEMU gets no display server: a live guest never opens a window of its own.
env -u DISPLAY -u WAYLAND_DISPLAY timeout --kill-after=5 30 "$cli" --library "$library" live "$id" "$iso"
[[ ! -e "$library.machines/$id.live" ]]
