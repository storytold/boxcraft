//! One lookup for the programs BoxCraft runs as separate processes.
//!
//! Order: the copy that ships with BoxCraft, in a fixed directory relative to the running
//! executable, then the system's. The current directory and relative `PATH` entries are never
//! searched. An explicit choice, such as `--emulate-with`, names its program directly.
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tool {
    QemuX86_64,
    QemuI386,
    QemuAarch64,
    QemuImg,
    Swtpm,
    Virtiofsd,
    Xorriso,
}

impl Tool {
    pub const ALL: [Self; 7] = [
        Self::QemuX86_64,
        Self::QemuI386,
        Self::QemuAarch64,
        Self::QemuImg,
        Self::Swtpm,
        Self::Virtiofsd,
        Self::Xorriso,
    ];

    /// The program's file name without the platform's executable suffix.
    pub fn name(self) -> &'static str {
        match self {
            Self::QemuX86_64 => "qemu-system-x86_64",
            Self::QemuI386 => "qemu-system-i386",
            Self::QemuAarch64 => "qemu-system-aarch64",
            Self::QemuImg => "qemu-img",
            Self::Swtpm => "swtpm",
            Self::Virtiofsd => "virtiofsd",
            Self::Xorriso => "xorriso",
        }
    }

    /// The QEMU system emulator for this host's own architecture.
    pub fn native_qemu() -> Self {
        if cfg!(target_arch = "aarch64") { Self::QemuAarch64 } else { Self::QemuX86_64 }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Shipped with BoxCraft in its fixed bundle directory.
    Bundled,
    /// Found on the system's `PATH` or, on macOS, in a package manager's usual folder.
    System,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub origin: Origin,
}

/// Whether BoxCraft runs in a Flatpak sandbox, where nothing can be installed beside it and most of the host is hidden.
pub fn sandboxed() -> bool {
    Path::new("/.flatpak-info").exists()
}

/// Whether `path` is a file the user picked in a Flatpak: it arrives through the document portal, a
/// FUSE mount at `/run/flatpak/doc` (`/run/user/UID/doc` before it is resolved) that has no file locks.
pub fn on_document_portal(path: &str) -> bool {
    let mut parts = path.split('/').skip(1);
    matches!(
        [parts.next(), parts.next(), parts.next(), parts.next()],
        [Some("run"), Some("flatpak"), Some("doc"), Some(_)] | [Some("run"), Some("user"), Some(_), Some("doc")]
    )
}

#[test]
fn only_document_portal_paths_are_recognised() {
    for path in ["/run/flatpak/doc/abc/a.iso", "/run/user/1000/doc/abc/a.iso"] {
        assert!(on_document_portal(path), "{path}");
    }
    for path in ["/run/flatpak/doc", "/home/me/doc/a.iso", "/run/user/doc/a.iso", "run/flatpak/doc/abc/a.iso", ""] {
        assert!(!on_document_portal(path), "{path}");
    }
}

/// Where a package keeps its own copy, for BoxCraft running from `exe`: `bin/` and `share/qemu/`
/// under `Contents/Resources/qemu` on macOS, and under a `qemu` folder beside the executable
/// otherwise: the Windows install folder, or the private `lib/boxcraft` folder of a tarball,
/// AppImage, Linux package or Flatpak.
pub fn bundle_dir_for(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    if cfg!(target_os = "macos") {
        return Some(dir.parent()?.join("Resources/qemu"));
    }
    Some(dir.join("qemu"))
}

/// The bundle directory of the running BoxCraft, when this package has one.
pub fn bundle_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    bundle_dir_for(&exe).filter(|dir| dir.is_dir())
}

/// Where a package keeps the Windows VirtIO drivers it carries, for BoxCraft running from `exe`: a
/// `virtio-win` folder beside the QEMU bundle folder, whether or not that holds a QEMU.
pub fn drivers_dir_for(exe: &Path) -> Option<PathBuf> {
    Some(bundle_dir_for(exe)?.with_file_name("virtio-win"))
}

/// The Windows VirtIO driver folder of the running BoxCraft, when this package has one. The folder
/// and the one holding it must belong to root or to the owner of the executable and must not be
/// writable by others, as a bundled QEMU's must. Its files are checked against the manifest built
/// into BoxCraft before any use.
pub fn bundled_drivers() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let dir = drivers_dir_for(&exe)?;
    let trusted = dir.is_dir() && dir.parent().is_some_and(owned) && owned(&dir);
    trusted.then_some(dir)
}

/// The bundled QEMU data folder, with its firmware and `firmware/` descriptors, when present.
pub fn bundle_share() -> Option<PathBuf> {
    let root = bundle_dir()?;
    let share = root.join("share/qemu");
    trusted(&root, &share).then_some(share)
}

/// Where `tool` is, bundled copy first. `None` when neither copy exists.
pub fn find(tool: Tool) -> Option<Found> {
    let mut dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    // Finder starts apps with a PATH that leaves out Homebrew and MacPorts.
    if cfg!(target_os = "macos") {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"].map(PathBuf::from));
    }
    // QEMU's Windows installer does not put its folder on PATH.
    if cfg!(target_os = "windows") {
        dirs.extend(std::env::var_os("ProgramFiles").map(|dir| Path::new(&dir).join("qemu")));
    }
    find_in(tool, bundle_dir().as_deref(), &dirs)
}

/// [`find`] with the bundle directory and the system folders given, so tests can use a synthetic tree.
pub fn find_in(tool: Tool, bundle: Option<&Path>, dirs: &[PathBuf]) -> Option<Found> {
    let file = format!("{}{}", tool.name(), std::env::consts::EXE_SUFFIX);
    if let Some(root) = bundle {
        let candidate = root.join("bin").join(&file);
        if trusted(root, &candidate) {
            return Some(Found { path: candidate, origin: Origin::Bundled });
        }
    }
    dirs.iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&file))
        .find(|candidate| candidate.is_file())
        .map(|path| Found { path, origin: Origin::System })
}

/// A command for `tool` as [`find`] resolves it. When nothing is found it names the bare
/// program, so spawning it fails with the usual not-found error.
pub fn command(tool: Tool) -> Command {
    Command::new(find(tool).map_or_else(|| PathBuf::from(tool.name()), |found| found.path))
}

/// A bundled entry is used only when it and every folder up to the bundle root are what the
/// package installed: no symbolic links, owned by root or by the owner of the BoxCraft
/// executable, and not writable by group or others.
fn trusted(root: &Path, entry: &Path) -> bool {
    let Ok(rest) = entry.strip_prefix(root) else { return false };
    let leaf_ok = if entry == root.join("share/qemu") {
        entry.is_dir()
    } else {
        entry.symlink_metadata().is_ok_and(|md| md.is_file())
    };
    if !leaf_ok {
        return false;
    }
    let mut chain = vec![root.to_path_buf()];
    for part in rest.components() {
        let next = chain.last().expect("root").join(part);
        chain.push(next);
    }
    chain.iter().all(|path| owned(path))
}

#[cfg(unix)]
fn owned(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let exe = std::env::current_exe().and_then(|exe| exe.metadata()).map(|md| md.uid());
    path.symlink_metadata().is_ok_and(|md| {
        !md.file_type().is_symlink()
            && md.mode() & 0o022 == 0
            && (md.uid() == 0 || exe.as_ref().is_ok_and(|uid| *uid == md.uid()))
    })
}

// shortcut: Windows checks only that the entry is not a link; the install folder's ACL is the
// installer's. Read the ACL if BoxCraft is ever installed per user in a shared folder.
#[cfg(not(unix))]
fn owned(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|md| !md.file_type().is_symlink())
}

#[cfg(test)]
mod tests {
    use super::{Origin, Tool, bundle_dir_for, drivers_dir_for, find_in};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn exe(dir: &Path, tool: Tool) -> std::path::PathBuf {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(format!("{}{}", tool.name(), std::env::consts::EXE_SUFFIX));
        fs::write(&path, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for p in [dir, &path] {
                fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        path
    }

    #[test]
    fn the_bundled_copy_wins_then_the_system_path_and_never_a_relative_entry() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("qemu");
        let system = tmp.path().join("system");
        let path = [PathBuf::from("."), system.clone()];
        assert_eq!(find_in(Tool::QemuImg, Some(&bundle), &path), None);
        let on_path = exe(&system, Tool::QemuImg);
        let found = find_in(Tool::QemuImg, Some(&bundle), &path).unwrap();
        assert_eq!((found.path, found.origin), (on_path.clone(), Origin::System));
        let bundled = exe(&bundle.join("bin"), Tool::QemuImg);
        let found = find_in(Tool::QemuImg, Some(&bundle), &path).unwrap();
        assert_eq!((found.path, found.origin), (bundled, Origin::Bundled));
        assert_eq!(find_in(Tool::QemuImg, None, &path).unwrap().path, on_path);
        assert_eq!(find_in(Tool::Swtpm, Some(&bundle), &path), None);
        assert_eq!(find_in(Tool::QemuImg, None, &[PathBuf::from("system")]), None);
    }

    #[test]
    fn a_bundle_entry_that_is_a_folder_is_not_used() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("qemu");
        fs::create_dir_all(bundle.join("bin/qemu-img")).unwrap();
        fs::create_dir_all(bundle.join("bin/qemu-img.exe")).unwrap();
        assert_eq!(find_in(Tool::QemuImg, Some(&bundle), &[]), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_writable_or_linked_bundle_entry_is_not_used() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("qemu");
        let qemu = exe(&bundle.join("bin"), Tool::QemuX86_64);
        fs::set_permissions(&bundle, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(find_in(Tool::QemuX86_64, Some(&bundle), &[]).is_some());
        fs::set_permissions(bundle.join("bin"), fs::Permissions::from_mode(0o777)).unwrap();
        assert_eq!(find_in(Tool::QemuX86_64, Some(&bundle), &[]), None);
        fs::set_permissions(bundle.join("bin"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&qemu, fs::Permissions::from_mode(0o775)).unwrap();
        assert_eq!(find_in(Tool::QemuX86_64, Some(&bundle), &[]), None);
        fs::remove_file(&qemu).unwrap();
        let elsewhere = exe(&tmp.path().join("elsewhere"), Tool::QemuX86_64);
        std::os::unix::fs::symlink(elsewhere, &qemu).unwrap();
        assert_eq!(find_in(Tool::QemuX86_64, Some(&bundle), &[]), None);
    }

    #[test]
    fn the_bundle_folder_is_fixed_relative_to_the_executable() {
        let exe = Path::new("/opt/BoxCraft/lib/boxcraft/boxcraft");
        let expected = if cfg!(target_os = "macos") {
            "/opt/BoxCraft/lib/Resources/qemu"
        } else {
            "/opt/BoxCraft/lib/boxcraft/qemu"
        };
        assert_eq!(bundle_dir_for(exe).unwrap(), Path::new(expected));
        if cfg!(target_os = "macos") {
            let app = Path::new("/Applications/BoxCraft.app/Contents/MacOS/boxcraft");
            assert_eq!(bundle_dir_for(app).unwrap(), Path::new("/Applications/BoxCraft.app/Contents/Resources/qemu"));
        }
    }

    #[test]
    fn the_drivers_sit_beside_the_qemu_bundle_folder() {
        let exe = if cfg!(target_os = "macos") {
            PathBuf::from("/Applications/BoxCraft.app/Contents/MacOS/boxcraft")
        } else {
            PathBuf::from("/usr/lib/boxcraft/boxcraft")
        };
        let qemu = bundle_dir_for(&exe).unwrap();
        let drivers = drivers_dir_for(&exe).unwrap();
        assert_eq!(drivers.parent(), qemu.parent());
        assert!(drivers.ends_with("virtio-win"));
    }
}
