#!/usr/bin/env bash
# Opt-in Linux x86-64 hardware test. Only this script's new QCOW2 receives writes.
set -euo pipefail
# No preferences file of the person running this decides what a new machine gets.
export BOXCRAFT_CONFIG_DIR=
cd "$(dirname "$0")/.."
for program in as ld xorriso jq python3 timeout qemu-img qemu-io qemu-system-x86_64; do
    command -v "$program" >/dev/null || { echo "Missing $program" >&2; exit 1; }
done
python3 -c "from PIL import Image"
cargo build --locked -j4 -p boxcraft-cli
cli=$(realpath "${CARGO_TARGET_DIR:-target}/debug/boxcraft-cli")
"$cli" check
scratch=$(mktemp -d /tmp/boxcraft-disk.XXXXXXXX)
library=$scratch/library.json
machine=
boxcraft_test() { timeout -k 2 20 "$cli" --library "$library" "$@"; }
wait_for_state() {
    for ((i=0; i<100; i++)); do
        if boxcraft_test status "$machine" 2>/dev/null | jq -e --arg state "$1" '.state == $state' >/dev/null; then
            return 0
        fi
        sleep 0.25
    done
    echo "Timed out waiting for $1" >&2
    return 1
}
cleanup() {
    if [[ -n "$machine" && -f "$library.machines/$machine/runtime.json" ]]; then
        boxcraft_test power "$machine" off --confirm >/dev/null 2>&1 || true
        wait_for_state off || { echo "Retaining $scratch until VM exit is confirmed" >&2; return 1; }
    fi
    rm -rf -- "$scratch"
}
trap cleanup EXIT
mkdir "$scratch/files"
as --32 scripts/boot-test.S -o "$scratch/cd.o"
as --32 scripts/boot-disk-test.S -o "$scratch/disk.o"
ld -m elf_i386 --oformat binary -Ttext 0x7c00 "$scratch/cd.o" -o "$scratch/files/boot.bin"
ld -m elf_i386 --oformat binary -Ttext 0x7c00 "$scratch/disk.o" -o "$scratch/disk.bin"
cd "$scratch"
xorriso -as mkisofs -quiet -V BOXCRAFT_TEST -no-emul-boot -b boot.bin -o live.iso files
machine=$(boxcraft_test create Persistence --memory-mib 256 --disk-gib 1 --firmware bios | jq -er .id)
[[ $machine =~ ^[0-9a-f-]{36}$ ]]
boxcraft_test disk "$machine"
image=$library.machines/$machine/disk.qcow2
[[ -f "$image" && ! -L "$image" ]]
boxcraft_test start "$machine" --installer "$scratch/live.iso"
wait_for_state off
rm live.iso

# Stand in for an OS installer. No guest code writes sectors, even on real drives.
qemu-io -f qcow2 -c 'write -q -s disk.bin 0 512' -c 'write -q -P 0xa5 512 512' "$image"
boxcraft_test snapshot "$machine" create Installed | jq -e '.snapshots == ["Installed"]'
qemu-io -f qcow2 -c 'write -q -P 0x42 512 512' -c 'read -q -P 0x42 512 512' "$image"
boxcraft_test snapshot "$machine" restore Installed --confirm
qemu-io -f qcow2 -c 'read -q -P 0xa5 512 512' "$image"
boxcraft_test start "$machine"
wait_for_state running
# Wait for the guest's blue banner. SeaBIOS can still be on screen after
# several seconds, especially on nested or busy hosts.
has_banner() {
    python3 - "$1" <<'PYTHON'
import sys
from PIL import Image
with Image.open(sys.argv[1]) as frame:
    red, green, blue = frame.convert("RGB").getpixel((0, 0))
    sys.exit(0 if blue > 140 and red < 20 and green < 20 else 1)
PYTHON
}
for ((frame=0; frame<30; frame++)); do
    sleep 0.5
    boxcraft_test capture "$machine" "$scratch/$frame.png" >/dev/null
    if has_banner "$scratch/$frame.png"; then break; fi
done
if ((frame == 30)); then echo "Disk guest banner missing" >&2; exit 1; fi
boxcraft_test power "$machine" pause
wait_for_state paused
if boxcraft_test start "$machine" 2>second-start.log; then echo "Unexpected second launch" >&2; exit 1; fi
# A running guest is snapshotted with its memory. Its powered-off snapshot holds none to load.
boxcraft_test snapshot "$machine" create Live | jq -e '.snapshots == ["Installed", "Live"]'
if boxcraft_test snapshot "$machine" restore Installed --confirm 2>disk-only.log; then echo "Disk-only snapshot loaded live" >&2; exit 1; fi
boxcraft_test snapshot "$machine" restore Live --confirm
wait_for_state paused
boxcraft_test snapshot "$machine" delete Live --confirm | jq -e '.snapshots == ["Installed"]'
boxcraft_test capture "$machine" "$scratch/paused.png" | jq -e '.width > 0 and .height > 0'
has_banner paused.png
boxcraft_test power "$machine" resume
wait_for_state off
boxcraft_test snapshot "$machine" delete Installed --confirm | jq -e '.snapshots == []'
boxcraft_test start "$machine"
boxcraft_test power "$machine" off --confirm
wait_for_state off
echo "Disk boot, restored marker, pause, live snapshot, capture, resume and power-off passed."
