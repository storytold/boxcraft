#!/usr/bin/env bash
# Nightly checks that need no compiler, macOS host or network: synthetic packaging/archive/plist/
# sign/release suites, Arch handoff launcher test, `bash -n` over packaging scripts, and PowerShell
# nightly policy tests when pwsh is installed.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
cd "$ROOT"

python3 packaging/nightly-tests.py
bash packaging/linux/nightly-arch-tar-test.sh

for script in \
  packaging/nightly-common.sh \
  packaging/linux/package.sh \
  packaging/linux/flatpak-bundle.sh \
  packaging/linux/flatpak-oci.sh \
  packaging/linux/nightly.sh \
  packaging/linux/nightly-launch.sh \
  packaging/linux/nightly-arch-launch.sh \
  packaging/linux/nightly-arch-tar.sh \
  packaging/macos/import-cert.sh \
  packaging/macos/nightly.sh \
  packaging/macos/nightly-lib.sh \
  packaging/macos/nightly-sign.sh \
  packaging/macos/nightly-verify.sh; do
  bash -n "$script"
done

if command -v pwsh >/dev/null; then
  TMP_PWSH="$(mktemp -d)"
  trap 'rm -rf -- "$TMP_PWSH"' EXIT
  pwsh -NoProfile -File packaging/windows/nightly-package-tests.ps1 -FixtureRoot "$TMP_PWSH"
  pwsh -NoProfile -File packaging/windows/nightly-signing-tests.ps1 -FixtureRoot "$TMP_PWSH"
fi

echo "Nightly checks passed"
