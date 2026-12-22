# shellcheck shell=bash
# Shared setup for the packaging scripts. Source it: `. "$(dirname "$0")/../env.sh"`.
#
# Exports:
#   ROOT                    workspace root
#   VERSION                 [workspace.package] version from Cargo.toml (override: BOXCRAFT_VERSION)
#   BOXCRAFT_BUILD_LABEL    optional label for a local or patched build (letters, digits, dots);
#                           compiled into `--version` and About, and appended to the package release
#   DIST                    output directory for release artifacts (default: $ROOT/dist/release)
#   BOXCRAFT_BUILD_SHA    git commit, recorded in the macOS Info.plist (BoxCraftBuildCommit)
#   BOXCRAFT_BUILD_DATE   UTC build date, YYYY-MM-DD
#   CARGO_TARGET_DIR        cargo's target dir (default: $ROOT/target)

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export ROOT

# The version lives in exactly one place: `[workspace.package] version` in the root Cargo.toml.
workspace_version() {
  awk '
    /^\[/ { in_pkg = ($0 == "[workspace.package]") ; next }
    in_pkg && $1 == "version" { gsub(/[" ]/, "", $3); print $3; exit }
  ' "$ROOT/Cargo.toml"
  return
}

VERSION="${BOXCRAFT_VERSION:-$(workspace_version)}"
if [[ -z "$VERSION" ]]; then
  echo "error: could not read [workspace.package] version from $ROOT/Cargo.toml" >&2
  exit 1
fi
export VERSION

# A labelled build says so in `--version` and About (the app's build info) and in its
# package release (packaging/linux/nfpm.yaml), so it can't be mistaken for the release.
if [[ -n "${BOXCRAFT_BUILD_LABEL:-}" ]]; then
  case "$BOXCRAFT_BUILD_LABEL" in
    *[!A-Za-z0-9.]* | .* | *.)
      echo "error: BOXCRAFT_BUILD_LABEL may hold only letters, digits and inner dots: $BOXCRAFT_BUILD_LABEL" >&2
      exit 1
      ;;
    *) ;;
  esac
  export BOXCRAFT_BUILD_LABEL
fi

DIST="${DIST:-$ROOT/dist/release}"
mkdir -p "$DIST"
export DIST

if [[ -z "${BOXCRAFT_BUILD_SHA:-}" ]]; then
  BOXCRAFT_BUILD_SHA="$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || true)"
fi
export BOXCRAFT_BUILD_SHA
export BOXCRAFT_BUILD_DATE="${BOXCRAFT_BUILD_DATE:-$(date -u +%Y-%m-%d)}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

# Emit a GitHub Actions warning (plain stderr outside Actions).
warn() {
  if [[ -n "${GITHUB_ACTIONS:-}" ]]; then echo "::warning::$*"; else echo "warning: $*" >&2; fi
  return
}

# Copy licence and readme files that exist into a package directory.
copy_docs() {
  local dest="$1" f
  for f in README.md LICENSE-MIT LICENSE-APACHE NOTICE ATTRIBUTION.md SECURITY.md; do
    if [[ -f "$ROOT/$f" ]]; then cp "$ROOT/$f" "$dest/"; fi
  done
  copy_font_licences "$dest"
  return
}

# Unpack the QEMU bundle that BOXCRAFT_QEMU_BUNDLE names (a boxcraft-qemu-*.tar.xz from
# packaging/qemu/build.sh) into DEST, which then holds qemu/, and copy its corresponding source
# archive into $DIST so the release publishes the two together. Without the source archive beside
# it the package is refused: BoxCraft never ships QEMU without its source (docs/BUNDLED-SOFTWARE.md).
# Unset, the package carries no QEMU and BoxCraft uses the system's.
add_qemu_bundle() {
  local dest="$1" bundle="${BOXCRAFT_QEMU_BUNDLE:-}" source
  [[ -n "$bundle" ]] || return 0
  source="${bundle%.tar.xz}-source.tar"
  if [[ ! -f "$bundle" || ! -f "$source" ]]; then
    echo "error: $bundle and its source archive $source must both exist" >&2
    exit 1
  fi
  if [[ -f "$(dirname "$bundle")/SHA256SUMS" ]]; then
    (cd "$(dirname "$bundle")" && grep -F -e "$(basename "$bundle")" -e "$(basename "$source")" SHA256SUMS | shasum -a 256 -c -)
  fi
  tar -xJf "$bundle" -C "$dest"
  [[ -f "$dest/qemu/share/doc/boxcraft-qemu/SOURCE-OFFER" ]] || { echo "error: $bundle has no SOURCE-OFFER" >&2; exit 1; }
  cp "$source" "$DIST/"
  echo "bundled $(basename "$bundle"); $(basename "$source") goes into the release beside it"
}

# The Windows 10 and 11 VirtIO drivers (packaging/virtio-win/extract.sh) into DEST/virtio-win, from
# BOXCRAFT_VIRTIO_WIN_ISO or a download of the pinned disc. Guided Windows setup makes its driver disc
# from them. BOXCRAFT_NO_VIRTIO_WIN=1 leaves them out: setup then downloads the whole disc when needed.
add_virtio_win() {
  local dest="$1"
  if [[ "${BOXCRAFT_NO_VIRTIO_WIN:-}" == 1 ]]; then
    warn "VirtIO drivers left out (BOXCRAFT_NO_VIRTIO_WIN=1): guided Windows setup will download the whole disc"
    return 0
  fi
  "$ROOT/packaging/virtio-win/extract.sh" "$dest" "${BOXCRAFT_VIRTIO_WIN_ISO:-}"
}

# Builds made with the optional craft-fonts input (CRAFT_FONTS_DIR, set for every release) embed
# its fonts, so the package carries their licences: fonts/<family>/OFL.txt -> OFL-<family>.txt.
copy_font_licences() {
  local dest="$1" f family
  [[ -n "${CRAFT_FONTS_DIR:-}" ]] || return 0
  for f in "$CRAFT_FONTS_DIR"/fonts/*/OFL.txt; do
    [[ -f "$f" ]] || continue
    family="$(basename "$(dirname "$f")")"
    cp "$f" "$dest/OFL-$family.txt"
  done
}

# Portable SHA-256 of a file (prints just the hash).
sha256() {
  local file="$1"
  if command -v sha256sum >/dev/null; then sha256sum "$file" | cut -d' ' -f1; else shasum -a 256 "$file" | cut -d' ' -f1; fi
  return
}
