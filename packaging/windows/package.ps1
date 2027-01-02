<#
.SYNOPSIS
  Build, sign and package BoxCraft for Windows.

.DESCRIPTION
  Produces, in $env:DIST (default: dist/release):
    boxcraft-<version>-windows-<arch>.msi   per-machine installer (WiX v5) with boxcraft.exe,
                                            boxcraft-cli.exe, boxcraft-server.exe and osinfo-db

  The binaries link the C runtime statically (+crt-static), so the MSI needs no Visual C++
  redistributable. Signing is delegated to the suite's shared script, which release.yml and
  windows-arm64.yml name in CRAFT_SIGN_SCRIPT (craft-common-actions setup-windows-signing),
  with CRAFT_SIGN_PRODUCT and CRAFT_SIGN_URL metadata. Local builds may stay unsigned only
  when no signing credentials are configured; otherwise configure the trusted shared signer.

  Needs: Rust (MSVC toolchain + the target), the Windows SDK (rc.exe, signtool.exe),
  and WiX v5: dotnet tool install --global wix --version 5.0.2

.EXAMPLE
  pwsh packaging/windows/package.ps1 -Arch x64
  pwsh packaging/windows/package.ps1 -Arch x86 -SkipBuild
  pwsh packaging/windows/package.ps1 -Arch arm64     # cross-compiled; needs the MSVC ARM64 build tools
#>
param(
  [ValidateSet('x64', 'x86', 'arm64')] [string] $Arch = 'x64',
  [switch] $SkipBuild,
  [switch] $Nightly,
  [switch] $BuildOnly
)
$ErrorActionPreference = 'Stop'
if ($BuildOnly -and -not $Nightly) { throw '-BuildOnly is only for secret-free nightly compilation' }
# Stable local builds may be unsigned only when no signing credentials are configured.
if (-not $Nightly -and -not $env:CRAFT_SIGN_SCRIPT) {
  $signingNames = 'WINDOWS_CERTIFICATE', 'WINDOWS_CERTIFICATE_PASSWORD', 'AZURE_TENANT_ID', 'AZURE_CLIENT_ID', 'AZURE_CLIENT_SECRET', 'AZURE_SIGNING_ENDPOINT', 'AZURE_SIGNING_ACCOUNT', 'AZURE_CERT_PROFILE'
  if ($signingNames | Where-Object { [Environment]::GetEnvironmentVariable($_) }) {
    throw 'Signing credentials are configured but CRAFT_SIGN_SCRIPT is not set; configure the shared signer and CRAFT_SIGN_PRODUCT and CRAFT_SIGN_URL before building'
  }
}
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path

function Invoke-Native([string] $What, [scriptblock] $Block) {
  Write-Output "==> $What"
  & $Block
  if ($LASTEXITCODE -ne 0) { throw "$What failed with exit code $LASTEXITCODE" }
}

# The version lives in one place: [workspace.package] version in the root Cargo.toml.
$Version = $env:BOXCRAFT_VERSION
if (-not $Version) {
  $inPkg = $false
  foreach ($line in Get-Content (Join-Path $Root 'Cargo.toml')) {
    if ($line -match '^\s*\[') { $inPkg = ($line.Trim() -eq '[workspace.package]'); continue }
    if ($inPkg -and $line -match '^\s*version\s*=\s*"([^"]+)"') { $Version = $Matches[1]; break }
  }
}
if (-not $Version) { throw 'could not read [workspace.package] version from Cargo.toml' }
# MSI ProductVersion is numeric (major.minor.build); pre-release tags are dropped there.
$MsiVersion = ($Version -split '-')[0]

$Target = switch ($Arch) { 'x64' { 'x86_64-pc-windows-msvc' } 'x86' { 'i686-pc-windows-msvc' } 'arm64' { 'aarch64-pc-windows-msvc' } }
$Dist = if ($env:DIST) { $env:DIST } else { Join-Path $Root 'dist\release' }
$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' }
New-Item -ItemType Directory -Force -Path $Dist | Out-Null

# Nightly requires the prepared commit and original run date explicitly; nightly.ps1 checks both.
if (-not $Nightly) {
  if (-not $env:BOXCRAFT_BUILD_SHA) { $env:BOXCRAFT_BUILD_SHA = (git -C $Root rev-parse HEAD 2>$null) }
  if (-not $env:BOXCRAFT_BUILD_DATE) { $env:BOXCRAFT_BUILD_DATE = (Get-Date).ToUniversalTime().ToString('yyyy-MM-dd') }
}

Write-Output "BoxCraft $Version for Windows $Arch ($Target)"

if ($Nightly) {
  & (Join-Path $PSScriptRoot 'nightly.ps1') -Arch $Arch -Version $Version -Target $Target -TargetDir $TargetDir -Dist $Dist -SkipBuild:$SkipBuild -BuildOnly:$BuildOnly
  return
}

if (-not $SkipBuild) {
  $env:BOXCRAFT_BUILD_CHANNEL = 'stable'
  # Static CRT: no VC++ redistributable needed. Scoped to the target so host build scripts and
  # proc-macros are unaffected.
  $flagVar = 'CARGO_TARGET_' + ($Target.ToUpper() -replace '-', '_') + '_RUSTFLAGS'
  [Environment]::SetEnvironmentVariable($flagVar, '-C target-feature=+crt-static')
  Invoke-Native "cargo build ($Target)" { cargo build --release --locked -p boxcraft -p boxcraft-cli -p boxcraft-server --target $Target }
}

$Bin = Join-Path $TargetDir "$Target\release"

# Check the binary's PE headers before packaging. Machine (COFF header) must match -Arch, so an
# x64 build can never ship labelled arm64. Subsystem (optional header): 2 = Windows GUI,
# 3 = console. The app must be GUI: no console window opens with it. The CLI and server are console programs.
function Get-PeHeader([string] $Path) {
  $bytes = [System.IO.File]::ReadAllBytes($Path)
  $pe = [BitConverter]::ToInt32($bytes, 0x3C)
  return @{ Machine = [BitConverter]::ToUInt16($bytes, $pe + 4); Subsystem = [BitConverter]::ToUInt16($bytes, $pe + 0x5C) }
}
$Machine = switch ($Arch) { 'x64' { 0x8664 } 'x86' { 0x14C } 'arm64' { 0xAA64 } }
$Exes = 'boxcraft.exe', 'boxcraft-cli.exe', 'boxcraft-server.exe'
foreach ($check in @(@('boxcraft.exe', 2), @('boxcraft-cli.exe', 3), @('boxcraft-server.exe', 3))) {
  $h = Get-PeHeader (Join-Path $Bin $check[0])
  if ($h.Machine -ne $Machine) { throw "$($check[0]) is for machine 0x$('{0:X}' -f $h.Machine), expected 0x$('{0:X}' -f $Machine) ($Arch)" }
  if ($h.Subsystem -ne $check[1]) { throw "$($check[0]) has PE subsystem $($h.Subsystem), expected $($check[1])" }
  Write-Output "ok $($check[0]): $Arch, PE subsystem $($h.Subsystem)"
}
if ((Get-Item -LiteralPath (Join-Path $Bin 'boxcraft.exe')).VersionInfo.ProductName -eq 'BoxCraft Nightly') {
  throw 'a nightly executable cannot be packaged as stable'
}
$Stage = Join-Path $TargetDir "windows-package\$Arch"
Remove-Item -Recurse -Force $Stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
foreach ($exe in $Exes) { Copy-Item (Join-Path $Bin $exe) $Stage }
# The project licences travel beside the binaries.
foreach ($f in 'LICENSE-MIT', 'LICENSE-APACHE', 'ATTRIBUTION.md') {
  Copy-Item (Join-Path $Root $f) $Stage
}
# The pinned osinfo-db snapshot, installed in osinfo-db beside the programs.
$Osinfo = @(Get-ChildItem (Join-Path $Root 'crates\io\assets\osinfo-db\*.tar.xz'))
if ($Osinfo.Count -ne 1) { throw "expected one osinfo-db snapshot, found $($Osinfo.Count)" }

function Invoke-Sign([string[]] $Files) {
  if ($env:CRAFT_SIGN_SCRIPT) { & $env:CRAFT_SIGN_SCRIPT @Files }
  else { Write-Warning "CRAFT_SIGN_SCRIPT is not set; left unsigned: $($Files -join ', ')" }
}
Invoke-Sign ($Exes | ForEach-Object { Join-Path $Stage $_ })

# QEMU, when BOXCRAFT_QEMU_BUNDLE names a Windows bundle from packaging/qemu/build.sh, in a qemu
# folder beside the programs. Its source archive must sit beside it and goes into the release
# with the MSI: BoxCraft never ships QEMU without its source (docs/BUNDLED-SOFTWARE.md).
$QemuArgs = @()
if ($env:BOXCRAFT_QEMU_BUNDLE) {
  $Bundle = $env:BOXCRAFT_QEMU_BUNDLE
  $Source = $Bundle -replace '\.tar\.xz$', '-source.tar'
  if (-not (Test-Path $Bundle) -or -not (Test-Path $Source)) { throw "$Bundle and its source archive $Source must both exist" }
  Invoke-Native 'tar' { tar -xf $Bundle -C $Stage }
  if (-not (Test-Path (Join-Path $Stage 'qemu\share\doc\boxcraft-qemu\SOURCE-OFFER'))) { throw "$Bundle has no SOURCE-OFFER" }
  Copy-Item $Source $Dist
  Invoke-Sign @(Get-ChildItem (Join-Path $Stage 'qemu\bin') -Include '*.exe', '*.dll' -Recurse | ForEach-Object FullName)
  $QemuArgs = @('-d', "QemuDir=$(Join-Path $Stage 'qemu')")
}

# The Windows 10 and 11 VirtIO drivers from the pinned Fedora Project disc, exactly the files
# packaging/virtio-win/MANIFEST lists, in a virtio-win folder beside the programs. The disc is
# BOXCRAFT_VIRTIO_WIN_ISO or a download. BOXCRAFT_NO_VIRTIO_WIN=1 leaves the drivers out.
# Keep the pin in sync with packaging/virtio-win/extract.sh and crates/io/src/catalog.rs.
$VirtioArgs = @()
if ($env:BOXCRAFT_NO_VIRTIO_WIN -ne '1') {
  $PinName = 'virtio-win-0.1.302.iso'
  $PinUrl = 'https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/archive-virtio/virtio-win-0.1.302-1/virtio-win-0.1.302.iso'
  $PinSha256 = '303f7ae40dad495d6ae474fdc571df58958a4dbc5c37a522d80f9a203867949d'
  $Iso = $env:BOXCRAFT_VIRTIO_WIN_ISO
  if (-not $Iso) {
    $Cache = Join-Path $TargetDir 'virtio-win'
    New-Item -ItemType Directory -Force $Cache | Out-Null
    $Iso = Join-Path $Cache $PinName
    # A cached copy that is not the pinned disc is removed and fetched again. A download is tried
    # three times, since a cut-off or error-page response is not the disc either.
    if ((Test-Path $Iso) -and (Get-FileHash -Algorithm SHA256 $Iso).Hash.ToLowerInvariant() -ne $PinSha256) {
      Remove-Item -Force $Iso
    }
    for ($Try = 1; -not (Test-Path $Iso) -and $Try -le 3; $Try++) {
      Remove-Item -Force -ErrorAction SilentlyContinue "$Iso.part"
      # Use the same client as packaging/virtio-win/extract.sh. Invoke-WebRequest has
      # received a small web page instead of the disc on both Windows runners.
      curl.exe --disable --fail --location --proto '=https' --silent --show-error --output "$Iso.part" $PinUrl
      if ($LASTEXITCODE -ne 0) {
        Write-Warning "Download $Try of $PinName failed with curl exit code $LASTEXITCODE"
        continue
      }
      $Got = Get-Item "$Iso.part"
      $GotSha = (Get-FileHash -Algorithm SHA256 $Got).Hash.ToLowerInvariant()
      if ($GotSha -eq $PinSha256) { Move-Item "$Iso.part" $Iso }
      else { Write-Warning "Download $Try of $PinName gave $($Got.Length) bytes with SHA-256 $GotSha, not the pinned disc" }
    }
    Remove-Item -Force -ErrorAction SilentlyContinue "$Iso.part"
    if (-not (Test-Path $Iso)) { throw "Three downloads of $PinUrl were not the pinned $PinName" }
  }
  $IsoSha = (Get-FileHash -Algorithm SHA256 $Iso).Hash.ToLowerInvariant()
  if ($IsoSha -ne $PinSha256) { throw "$Iso ($((Get-Item $Iso).Length) bytes, SHA-256 $IsoSha) is not the pinned $PinName" }
  # The disc keeps most files as hard links to another Windows version's copy, so all of it is
  # unpacked and only the listed files are copied out. tar.exe is bsdtar, which reads ISO images.
  $Disc = Join-Path ([System.IO.Path]::GetTempPath()) "boxcraft-virtio-$PID"
  New-Item -ItemType Directory -Force $Disc | Out-Null
  try {
    Invoke-Native 'tar' { tar -xf $Iso -C $Disc }
    $VirtioDir = Join-Path $Stage 'virtio-win'
    foreach ($Line in Get-Content (Join-Path $Root 'packaging\virtio-win\MANIFEST')) {
      $Sum, $Rel = $Line -split '  ', 2
      $From = Join-Path $Disc $Rel
      $To = Join-Path $VirtioDir $Rel
      New-Item -ItemType Directory -Force (Split-Path $To) | Out-Null
      Copy-Item $From $To
      if ((Get-FileHash -Algorithm SHA256 $To).Hash.ToLowerInvariant() -ne $Sum) { throw "$Rel does not match packaging\virtio-win\MANIFEST" }
    }
  } finally {
    Remove-Item -Recurse -Force $Disc
  }
  $VirtioArgs = @('-d', "VirtioWinDir=$VirtioDir")
}

# ---- MSI ---------------------------------------------------------------------------------------
$Msi = Join-Path $Dist "boxcraft-$Version-windows-$Arch.msi"
Invoke-Native 'wix build' {
  wix build (Join-Path $PSScriptRoot 'boxcraft.wxs') -arch $Arch `
    (Join-Path $PSScriptRoot 'installer-ui.wxs') `
    -d "Version=$MsiVersion" -d "BinDir=$Stage" -d "IconPath=$(Join-Path $Root 'assets\app-icon\boxcraft.ico')" `
    -d "OsinfoArchive=$($Osinfo[0].FullName)" @QemuArgs @VirtioArgs `
    -o $Msi
}
# Inspect the built MSI, not just the XML, before signing/publishing it. In a child process, so
# its Windows Installer database handle is gone before signtool opens the MSI.
Invoke-Native 'test-msi' { & (Get-Process -Id $PID).Path -NoProfile -File (Join-Path $PSScriptRoot 'test-msi.ps1') $Msi }
# wix writes its debug symbols (.wixpdb) next to the MSI; keep them out of the release assets.
Remove-Item -Force -ErrorAction SilentlyContinue ([IO.Path]::ChangeExtension($Msi, '.wixpdb'))
Invoke-Sign @($Msi)

# Smoke-test the binary when this machine can run it. An ARM64 build made on an x64 runner can't run
# here; .github/workflows/windows-arm64.yml installs and runs it on ARM64 instead. The exe is a GUI
# program, so its output is redirected to a file rather than read from the pipeline.
$HostArch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()
if ($Arch -ne 'arm64' -or $HostArch -eq 'arm64') {
  $Out = Join-Path ([IO.Path]::GetTempPath()) "boxcraft-version-$([IO.Path]::GetRandomFileName()).txt"
  $p = Start-Process (Join-Path $Stage 'boxcraft.exe') -ArgumentList '--version' -Wait -PassThru -NoNewWindow -RedirectStandardOutput $Out
  $Printed = (Get-Content -Raw -LiteralPath $Out).Trim()
  Remove-Item -Force $Out -ErrorAction SilentlyContinue
  if ($p.ExitCode -ne 0 -or $Printed -notmatch '^boxcraft ') { throw "boxcraft --version exited $($p.ExitCode), printed '$Printed'" }
  Write-Output "ok boxcraft --version: $Printed"
} else {
  Write-Output "skipping boxcraft --version: an $Arch build doesn't run on this $HostArch machine"
}
Get-Item $Msi | Format-Table Name, Length
