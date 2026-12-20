# shellcheck shell=bash
# Copies the shared libraries the bundled programs need into the bundle, records each one with
# its package, version and licence in LIBRARIES, keeps its licence files, and fetches its source
# into $WORK/lib-sources for the source archive. Sourced by build.sh, which sets OS, BUNDLE, DOC
# and WORK. Libraries that every installation of the OS has (glibc, macOS and Windows system
# libraries) stay with the OS and are not copied.

record() { printf '%s\n' "$*" >>"$DOC/LIBRARIES"; }

# One row of COMPONENTS, which BoxCraft's licences page shows: name, version, licence, source.
component() { printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" >>"$DOC/COMPONENTS"; }

# SPDX licence of a library, by its source package (Ubuntu), formula (Homebrew) or MSYS2 base
# name. Each was read from the library's own licence files; the copies in licenses/ are the
# authority. An unknown library fails the build until someone reads its terms and adds it here.
license_of() {
  case "$1" in
    glib | glib2 | glib2.0) echo "LGPL-2.1-or-later" ;;
    pixman) echo "MIT" ;;
    libslirp) echo "BSD-3-Clause" ;;
    zlib) echo "Zlib" ;;
    nettle) echo "LGPL-3.0-or-later OR GPL-2.0-or-later" ;;
    dtc | device-tree-compiler) echo "BSD-2-Clause OR GPL-2.0-or-later" ;;
    pcre2) echo "BSD-3-Clause WITH PCRE2-exception" ;;
    pcre3) echo "BSD-3-Clause" ;;
    libcap-ng) echo "LGPL-2.1-or-later" ;;
    attr) echo "LGPL-2.1-or-later" ;;
    libffi) echo "MIT" ;;
    gmp) echo "LGPL-3.0-or-later OR GPL-2.0-or-later" ;;
    util-linux) echo "LGPL-2.1-or-later" ;;
    libselinux) echo "LicenseRef-libselinux-public-domain" ;;
    gettext) echo "LGPL-2.1-or-later" ;;
    libiconv) echo "LGPL-2.1-or-later" ;;
    gcc | gcc-*) echo "GPL-3.0-or-later WITH GCC-exception-3.1" ;;
    winpthreads | winpthreads-git) echo "MIT AND BSD-3-Clause" ;;
    *) echo "error: no licence recorded for library $1; read its terms and add it to license_of" >&2; return 1 ;;
  esac
}

bundle_libraries() {
  case "$OS" in
    linux) linux_libraries ;;
    macos) macos_libraries ;;
    windows) windows_libraries ;;
  esac
}

# glibc and the dynamic loader: part of the system on every glibc distribution.
LINUX_SYSTEM='^(linux-vdso|ld-linux.*|libc|libm|libdl|libpthread|librt|libresolv|libutil)\.so'

deb_package() {
  local path=$1 alt
  dpkg -S "$path" 2>/dev/null && return
  alt=$(readlink -f "$path")
  dpkg -S "$alt" 2>/dev/null && return
  case "$alt" in /usr/*) dpkg -S "${alt#/usr}" 2>/dev/null ;; *) dpkg -S "/usr$alt" 2>/dev/null ;; esac
}

linux_libraries() {
  local path name pkg src module
  mkdir -p "$BUNDLE/lib"
  for path in $(ldd "$BUNDLE"/bin/* | awk '$2 == "=>" && $3 ~ /^\// {print $3}' | sort -u); do
    name=$(basename "$path")
    [[ "$name" =~ $LINUX_SYSTEM ]] && continue
    cp -L "$path" "$BUNDLE/lib/$name"
    chmod 644 "$BUNDLE/lib/$name"
    pkg=$(deb_package "$path" | head -n1 | cut -d: -f1)
    [[ -n "$pkg" ]] || { echo "error: no package owns $path" >&2; exit 1; }
    src=$(dpkg-query -W -f='${source:Package}=${source:Version}' "$pkg")
    record "$name  bundled  $pkg $(dpkg-query -W -f='${Version}' "$pkg")  source $src  licence licenses/$pkg.copyright"
    component "$name (Ubuntu $pkg)" "${src#*=}" "$(license_of "${src%%=*}")" "Ubuntu 22.04 source package ${src%%=*}, in the source archive"
    cp "/usr/share/doc/$pkg/copyright" "$DOC/licenses/$pkg.copyright"
    (cd "$WORK/lib-sources" && apt-get source --download-only -qq "$src" >/dev/null)
  done
  # The programs find the copies first; the copies find each other.
  # shellcheck disable=SC2016 # $ORIGIN is for the dynamic loader, not the shell
  local origin='$ORIGIN'
  patchelf --set-rpath "$origin/../lib" "$BUNDLE"/bin/*
  for path in "$BUNDLE"/lib/*.so*; do patchelf --set-rpath "$origin" "$path"; done
  for module in "$BUNDLE"/lib/qemu/*.so; do
    [[ -e "$module" ]] || continue
    patchelf --set-rpath "$origin/.." "$module"
    # Only what the module itself names: libpulse for sound, libusb for USB passthrough.
    for name in $(objdump -p "$module" | awk '$1 == "NEEDED" {print $2}'); do
      [[ "$name" =~ $LINUX_SYSTEM || -e "$BUNDLE/lib/$name" ]] && continue
      record "$name  from the system, only for $(basename "$module")"
      component "$name" "from the system" "not bundled" "loaded only by $(basename "$module"), when that feature is used"
    done
  done
  sort -u -o "$DOC/LIBRARIES" "$DOC/LIBRARIES"
  sort -u -o "$DOC/COMPONENTS" "$DOC/COMPONENTS"
}

macos_libraries() {
  local brew queue file dep name real formula version
  brew=$(brew --prefix)
  mkdir -p "$BUNDLE/lib"
  queue=("$BUNDLE"/bin/*)
  while ((${#queue[@]})); do
    file=${queue[0]}
    queue=("${queue[@]:1}")
    for dep in $(otool -L "$file" | awk 'NR > 1 {print $1}'); do
      case "$dep" in "$brew"/*) ;; *) continue ;; esac
      name=$(basename "$dep")
      if [[ ! -e "$BUNDLE/lib/$name" ]]; then
        real=$(cd "$(dirname "$dep")" && pwd -P)/$(basename "$(readlink "$dep" || echo "$dep")")
        cp -L "$dep" "$BUNDLE/lib/$name"
        chmod 644 "$BUNDLE/lib/$name"
        install_name_tool -id "@loader_path/$name" "$BUNDLE/lib/$name"
        queue+=("$BUNDLE/lib/$name")
        # Cellar/<formula>/<version>/lib/...
        formula=$(echo "$real" | sed -n 's|.*/Cellar/\([^/]*\)/\([^/]*\)/.*|\1|p')
        version=$(echo "$real" | sed -n 's|.*/Cellar/\([^/]*\)/\([^/]*\)/.*|\2|p')
        record "$name  bundled  Homebrew $formula $version  licence licenses/$formula-*"
        component "$name (Homebrew $formula)" "$version" "$(license_of "$formula")" "Homebrew $formula source tarball, in the source archive"
        for lic in "$brew/Cellar/$formula/$version"/{LICENSE,COPYING,COPYRIGHT,NOTICE}*; do
          [[ -f "$lic" ]] && cp "$lic" "$DOC/licenses/$formula-$(basename "$lic")"
        done
        brew fetch --quiet --build-from-source --formula "$formula" >/dev/null
        cp "$(brew --cache --build-from-source --formula "$formula")" "$WORK/lib-sources/"
      fi
      case "$file" in
        "$BUNDLE"/bin/*) install_name_tool -change "$dep" "@executable_path/../lib/$name" "$file" ;;
        *) install_name_tool -change "$dep" "@loader_path/$name" "$file" ;;
      esac
    done
  done
  # Rewriting load commands breaks the linker's ad hoc signature. Sign again ad hoc, the emulators
  # with the hypervisor entitlement HVF needs; packaging/macos/package.sh signs for release.
  codesign --force --sign - "$BUNDLE"/lib/*.dylib "$BUNDLE/bin/qemu-img"
  codesign --force --sign - --entitlements "$HERE/../macos/qemu.entitlements" "$BUNDLE"/bin/qemu-system-*
  sort -u -o "$DOC/LIBRARIES" "$DOC/LIBRARIES"
  sort -u -o "$DOC/COMPONENTS" "$DOC/COMPONENTS"
}

windows_libraries() {
  local dep name owner pkg version base
  for dep in $(ldd "$BUNDLE"/bin/*.exe | awk '$3 ~ /^\/ucrt64\// {print $3}' | sort -u); do
    name=$(basename "$dep")
    cp "$dep" "$BUNDLE/bin/$name"
    owner=$(pacman -Qqo "$dep")
    version=$(pacman -Q "$owner" | cut -d' ' -f2)
    # The source package is named after the package base, which pacman records but does not print.
    base=$(sed -n '/^%BASE%$/{n;p;}' "/var/lib/pacman/local/$owner-$version/desc")
    record "$name  bundled  MSYS2 $owner $version  source $base-$version  licence licenses/$owner-*"
    component "$name (MSYS2 $owner)" "$version" "$(license_of "${base#mingw-w64-}")" "MSYS2 source package $base-$version, in the source archive"
    for lic in /ucrt64/share/licenses/"${owner#mingw-w64-ucrt-x86_64-}"/*; do
      [[ -f "$lic" ]] && cp "$lic" "$DOC/licenses/$owner-$(basename "$lic")"
    done
    if [[ ! -s "$WORK/lib-sources/$base-$version.src.tar.zst" ]]; then
      curl --proto '=https' -fsSL -o "$WORK/lib-sources/$base-$version.src.tar.zst" \
        "https://repo.msys2.org/mingw/sources/$base-$version.src.tar.zst"
    fi
  done
  sort -u -o "$DOC/LIBRARIES" "$DOC/LIBRARIES"
  sort -u -o "$DOC/COMPONENTS" "$DOC/COMPONENTS"
}
