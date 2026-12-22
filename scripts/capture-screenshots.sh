#!/usr/bin/env bash
# Linux x86-64 with KVM and QEMU. Draws the real desktop offscreen with the walk in
# crates/ui-egui/src/shots.rs and boots real guests. See docs/SCREENSHOTS.md.
set -euo pipefail
cd "$(dirname "$0")/.."
download=false ubuntu=false windows= work=
while (($#)); do
    case $1 in
        --download) download=true ;;
        --ubuntu) ubuntu=true ;;
        --windows) windows=$(realpath "$2"); shift ;;
        -*) work= ; break ;;
        *) work=$1 ;;
    esac
    shift
done
if [[ -z $work || -e $work ]]; then
    echo "usage: $0 [--download] [--ubuntu] [--windows WIN11.iso] NEW_DIRECTORY" >&2
    echo "NEW_DIRECTORY is read in a few captures: use a short neutral path such as /var/tmp/demo" >&2
    exit 2
fi
cargo build --locked -p boxcraft-cli
bin=$(realpath "${CARGO_TARGET_DIR:-target}/debug")
walker=$(cargo test --locked -p boxcraft-ui-egui --lib --no-run --message-format=json |
    sed -n 's/.*"executable":"\([^"]*boxcraft_ui_egui-[^"]*\)".*/\1/p' | tail -n 1)
"$bin/boxcraft-cli" check
cache=$PWD/target/screenshot-media
images=(debian freedos alpine-extended)
if $ubuntu; then images+=(ubuntu-server); fi
mkdir -p "$cache"
if $download; then
    for image in "${images[@]}"; do "$bin/boxcraft-cli" download "$image" "$cache"; done
fi
mkdir -p "$work"/{Media,Shared,shots,steps}
work=$(realpath "$work")
for image in "${images[@]}"; do
    name=$("$bin/boxcraft-cli" catalog | python3 -c 'import json, sys; print(next(e["filename"] for e in json.load(sys.stdin) if e["id"] == sys.argv[1]))' "$image")
    cp --reflink=auto "$cache/$name" "$work/Media/"
done
if [[ -n $windows ]]; then cp --reflink=auto "$windows" "$work/Media/windows11.iso"; fi

# Nothing of the session is reachable: no display, no session bus, a home of its own.
unset DISPLAY WAYLAND_DISPLAY
export DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent
export HOME=$work XDG_CONFIG_HOME=$work/.config XDG_DATA_HOME=$work/.local/share XDG_CACHE_HOME=$work/.cache
cli() { "$bin/boxcraft-cli" --library "$work/library.json" "$@"; }
id() { cli list | python3 -c 'import json, sys; print(next(m["id"] for m in json.load(sys.stdin) if m["config"]["name"] == sys.argv[1]))' "$1"; }
walk() {
    sed "s|@WORK@|$work|g" "scripts/shots/$1.steps" >"$work/steps/$1.txt"
    BOXCRAFT_SHOTS=$work/shots BOXCRAFT_SHOTS_LIBRARY=$work/library.json BOXCRAFT_SHOTS_SCRIPT=$work/steps/$1.txt \
        "$walker" walk_the_desktop --ignored >"$work/steps/$1.log" 2>&1 || { cat "$work/steps/$1.log"; exit 1; }
    if [[ -s $work/shots/log.txt ]]; then
        echo "$1: a step did not find its widget" >&2
        cat "$work/shots/log.txt" >&2
        exit 1
    fi
}
# The Screenshot button's newest file.
guest_png() { mv "$(ls -t "$work"/Screenshots/BoxCraft-*.png | head -n 1)" "$work/shots/$1.png"; }
stop() { cli power "$1" off --confirm >/dev/null 2>&1 || true; }

walk 01-get-started
cli create "Ubuntu Server" --guest "Ubuntu Server" --cpus 2 --memory-mib 4096 --network nat >/dev/null
cli create "Windows 11" --guest "Windows 11" --architecture x86_64 --firmware bios --cpus 2 --memory-mib 4096 --disk-gib 64 >/dev/null
walk 02-debian
guest_png debian-installer
walk 03-freedos
guest_png freedos-shell

cli create Alpine --iso "$work/Media/alpine-extended-3.25.1-x86_64.iso" --network nat >/dev/null
alpine=$(id Alpine)
trap 'stop "$alpine"; stop "$(id "Ubuntu Server")"' EXIT
walk 04-alpine-install
cli forward "$alpine" --rule tcp:2222:22 --rule tcp:8080:80 >/dev/null
echo hello >"$work/Shared/notes.txt"
cli share "$alpine" --folder "docs=$work/Shared" >/dev/null
cli snapshot "$alpine" create "Fresh install" >/dev/null
cli snapshot "$alpine" create "Before updates" >/dev/null
cli edit "$alpine" --notes "Test box for the docs. Login: demo." >/dev/null
cli edit "$(id Debian)" --group Lab >/dev/null
cli edit "$(id FreeDOS)" --group Lab --favorite true >/dev/null
walk 05-alpine-pages
walk 06-alpine-traffic
truncate -s 1474560 "$work/Media/drivers.img"
cli data-disk "$alpine" --add 4 >/dev/null
cli optical "$alpine" --iso "$work/Media/alpine-extended-3.25.1-x86_64.iso" >/dev/null
cli floppy "$alpine" --image "$work/Media/drivers.img" >/dev/null
walk 07-alpine-storage

if $ubuntu; then
    server=$(id "Ubuntu Server")
    walk 08-ubuntu-review
    printf 'correct-horse-battery\n' | cli install "$server" "$work/Media/ubuntu-24.04.5-live-server-amd64.iso" \
        --user demo --hostname boxcraft --password-stdin >/dev/null
    until cli status "$server" | grep -q '"state":"off"'; do sleep 10; done
    walk 09-ubuntu-first-boot
    walk 10-ubuntu
fi
if [[ -n $windows ]]; then walk 11-windows; fi
rm -f "$work"/shots/*.txt
echo "Review the $(ls "$work"/shots/*.png | wc -l) PNGs in $work/shots before copying them to docs/"
