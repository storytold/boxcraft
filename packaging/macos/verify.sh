#!/usr/bin/env bash
# Check the macOS release artifact exactly as users download it:
#
#   $DIST/boxcraft-<version>-macos-<arch>.dmg   signed, notarized, ticket stapled; the BoxCraft.app
#                                                inside is Developer ID signed with the hardened
#                                                runtime, timestamped, and carries its own ticket
#
# Usage: packaging/macos/verify.sh [--arch universal|aarch64|x86_64]
#
# With a real signing identity and notarization credentials in the environment (the same
# MACOS_SIGN_IDENTITY / APPLE_ID / APPLE_PASSWORD / APPLE_TEAM_ID that package.sh uses), every
# check is strict and a failure exits non-zero. Without them (local ad-hoc builds, or a release run
# whose secrets are missing) only the signatures' integrity is checked and the rest is a warning,
# matching package.sh. Nothing here reads or prints a secret's value; it only tests whether one is set.
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"

ARCH=universal
while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch) ARCH="$2"; shift 2 ;;
    -h | --help) sed -n '2,14p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
case "$ARCH" in
  universal) WANT_ARCHS="x86_64 arm64" ;;
  aarch64) WANT_ARCHS="arm64" ;;
  x86_64) WANT_ARCHS="x86_64" ;;
  *) echo "unknown --arch $ARCH" >&2; exit 2 ;;
esac

DMG="$DIST/boxcraft-$VERSION-macos-$ARCH.dmg"
IDENTITY="${MACOS_SIGN_IDENTITY:--}"
STRICT=0
if [[ "$IDENTITY" != "-" ]] && [[ -n "${APPLE_ID:-}" ]] && [[ -n "${APPLE_PASSWORD:-}" ]] && [[ -n "${APPLE_TEAM_ID:-}" ]]; then
  STRICT=1
fi

FAILED=0
fail() {
  if [[ "$STRICT" = 1 ]]; then
    echo "error: $*" >&2
    FAILED=1
  else
    warn "$* (expected without signing secrets)"
  fi
}

# spctl's online ticket lookup can lag a few seconds behind notarytool's "Accepted".
assess() {
  local out attempt tries=1
  [[ "$STRICT" = 1 ]] && tries=5
  for attempt in $(seq "$tries"); do
    if out="$(spctl "$@" 2>&1)"; then
      printf '%s\n' "$out"
      return 0
    fi
    [[ "$attempt" = "$tries" ]] || sleep 10
  done
  printf '%s\n' "$out"
  return 1
}

# `stapler validate` asks Apple's CloudKit service too, which sometimes drops the connection
# (error 68) though the ticket is there.
validate_staple() {
  local target="$1" attempt
  for attempt in 1 2 3 4 5; do
    xcrun stapler validate "$target" && return 0
    [[ "$attempt" = 5 ]] || sleep $((attempt * 20))
  done
  return 1
}

if [[ ! -f "$DMG" ]]; then
  echo "error: missing $DMG" >&2
  exit 1
fi

WORK="$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/boxcraft-verify.XXXXXX")"
MOUNT="$WORK/dmg"
cleanup() {
  hdiutil detach "$MOUNT" -quiet >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT

# ---- DMG ---------------------------------------------------------------------------------------
echo "==> $(basename "$DMG")"
# Integrity first: this must hold even for ad-hoc builds.
codesign --verify --strict --verbose=2 "$DMG"
if [[ "$STRICT" = 1 ]]; then
  validate_staple "$DMG" || fail "no notarization ticket stapled to the DMG"
  assess --assess --type open --context context:primary-signature -vv "$DMG" \
    || fail "Gatekeeper rejects the DMG"
fi

# ---- BoxCraft.app inside the DMG --------------------------------------------------------------
mkdir -p "$MOUNT"
hdiutil attach -nobrowse -readonly -mountpoint "$MOUNT" "$DMG" >/dev/null
APP="$MOUNT/BoxCraft.app"
BIN="$APP/Contents/MacOS/boxcraft"
if [[ ! -x "$BIN" ]]; then
  echo "error: $(basename "$DMG") has no BoxCraft.app/Contents/MacOS/boxcraft" >&2
  exit 1
fi

archs="$(lipo -archs "$BIN")"
for a in $WANT_ARCHS; do
  case " $archs " in
    *" $a "*) ;;
    *) echo "error: BoxCraft lacks $a (has: $archs)" >&2; exit 1 ;;
  esac
done

# Everything a guest needs is inside the app: the CLI, the server and the virtualization helper,
# which alone carries the entitlement that lets it start a machine. These fail in every mode.
for exe in boxcraft-cli boxcraft-server boxcraft-vz; do
  if [[ ! -x "$APP/Contents/MacOS/$exe" ]]; then
    echo "error: BoxCraft.app has no Contents/MacOS/$exe" >&2
    exit 1
  fi
done
if ! codesign -d --entitlements - "$APP/Contents/MacOS/boxcraft-vz" 2>/dev/null | grep -q com.apple.security.virtualization; then
  echo "error: boxcraft-vz is not signed with the virtualization entitlement, so no guest can start" >&2
  exit 1
fi
if [[ ! -d "$APP/Contents/Resources/osinfo-db" ]]; then
  echo "error: BoxCraft.app has no Contents/Resources/osinfo-db" >&2
  exit 1
fi

codesign --verify --strict --deep --verbose=2 "$APP"
details="$(codesign -d --verbose=2 "$APP" 2>&1)"
printf '%s\n' "$details" | grep -E '^(Identifier|Format|CodeDirectory|Authority|Timestamp|TeamIdentifier)[= ]' || true

printf '%s\n' "$details" | grep -Eq '^CodeDirectory .*flags=0x[0-9a-f]+\([^)]*runtime' \
  || fail "BoxCraft.app is not signed with the hardened runtime"
printf '%s\n' "$details" | grep -q '^Authority=Developer ID Application:' \
  || fail "BoxCraft.app is not signed with a Developer ID Application identity"
printf '%s\n' "$details" | grep -q '^Timestamp=' \
  || fail "BoxCraft.app signature has no secure timestamp"
if [[ -n "${APPLE_TEAM_ID:-}" ]]; then
  printf '%s\n' "$details" | grep -qx "TeamIdentifier=$APPLE_TEAM_ID" \
    || fail "BoxCraft.app is signed by a different team"
fi
if [[ "$STRICT" = 1 ]]; then
  validate_staple "$APP" || fail "no notarization ticket stapled to BoxCraft.app"
  if gk="$(assess --assess --type execute -vv "$APP")"; then
    printf '%s\n' "$gk"
    printf '%s\n' "$gk" | grep -q 'source=Notarized Developer ID' \
      || fail "Gatekeeper accepts BoxCraft.app but not as notarized"
  else
    printf '%s\n' "$gk"
    fail "Gatekeeper rejects BoxCraft.app (not notarized?)"
  fi
fi

if [[ "$FAILED" != 0 ]]; then
  echo "error: macOS artifacts failed verification" >&2
  exit 1
fi

if [[ "$STRICT" = 1 ]]; then
  result="signed (Developer ID, hardened runtime), notarized; DMG and app stapled"
else
  result="signature intact; Developer ID and notarization not required (no signing secrets)"
fi
echo "==> verified: $result"
if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
  echo "- macOS \`$(basename "$DMG")\`: $result" >>"$GITHUB_STEP_SUMMARY"
fi
