//! The Windows VirtIO drivers a BoxCraft package carries (`packaging/virtio-win`), and the driver
//! disc guided Windows setup makes from them. The drivers are the Fedora Project's virtio-win for
//! Windows 10 and 11 on x64 and Arm64, unchanged and without debug symbols. A guest that needs
//! anything else takes the whole pinned disc from the catalog instead.
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Every bundled file, one `SHA-256  path` line each, as `packaging/virtio-win/extract.sh` wrote and
/// checked them. Built into BoxCraft, so a changed or missing file in the package is noticed.
const MANIFEST: &str = include_str!("../../../packaging/virtio-win/MANIFEST");

/// The name of the disc made from the bundle. The answer file finds its files by path on every
/// drive letter, not by this label.
const LABEL: &str = "VIRTIO_WIN";

fn entries(manifest: &str) -> impl Iterator<Item = (&str, &str)> {
    manifest.lines().filter_map(|line| line.split_once("  "))
}

fn sha256(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Every file `manifest` names is a regular file under `dir` with the SHA-256 it records.
fn verify_in(manifest: &str, dir: &Path) -> Result<(), String> {
    let reinstall = "Reinstall BoxCraft, or install without the bundled drivers to download the whole disc.";
    for (sum, rel) in entries(manifest) {
        if rel.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
            return Err(format!("The driver manifest names an unsafe path: {rel}"));
        }
        let path = dir.join(rel);
        let regular = fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file());
        if !regular {
            return Err(format!("The bundled driver file {rel} is missing. {reinstall}"));
        }
        let found = sha256(&path).map_err(|e| format!("The bundled driver file {rel} cannot be read ({e})."))?;
        if found != sum {
            return Err(format!("The bundled driver file {rel} was changed. {reinstall}"));
        }
    }
    Ok(())
}

/// A driver disc made from the bundle, in a private temporary folder that goes when this is dropped.
/// Keep it until QEMU has opened the disc: QEMU then keeps it open through every restart.
pub struct Disc {
    pub path: PathBuf,
    _dir: tempfile::TempDir,
}

/// Checks every bundled file in `dir` against the manifest built into BoxCraft, then writes a
/// driver disc of exactly those files, in their folders. Needs xorriso, as the rest of guided setup does.
pub fn disc(dir: &Path) -> Result<Disc, String> {
    verify_in(MANIFEST, dir)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix("boxcraft-drivers-");
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    let staging =
        builder.tempdir().map_err(|e| format!("Cannot prepare the driver disc in temporary storage ({e})"))?;
    let grafts: Vec<String> =
        entries(MANIFEST).map(|(_, rel)| format!("{rel}={}", dir.join(rel).to_string_lossy())).collect();
    let mut args = vec!["-as", "mkisofs", "-quiet", "-V", LABEL, "-J", "-r", "-graft-points", "-o", "virtio-win.iso"];
    args.extend(grafts.iter().map(String::as_str));
    crate::guided::run_xorriso(staging.path(), &args)?;
    Ok(Disc { path: staging.path().join("virtio-win.iso"), _dir: staging })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_lists_the_modern_drivers_and_the_licence_once_each_and_no_symbols() {
        let paths: Vec<&str> = entries(MANIFEST).map(|(_, rel)| rel).collect();
        assert_eq!(paths.len(), MANIFEST.lines().count(), "every line is `SHA-256  path`");
        let mut unique = paths.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), paths.len());
        // What guided setup's answer file installs on an Arm64 machine, and the terms that must travel along.
        for needed in ["NetKVM/w11/ARM64/netkvm.inf", "NetKVM/w11/ARM64/netkvm.cat", "virtio-win_license.txt"] {
            assert!(paths.contains(&needed), "{needed}");
        }
        for (sum, rel) in entries(MANIFEST) {
            assert!(sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()), "{rel}");
            assert!(!rel.ends_with(".pdb"), "{rel}");
            let modern =
                ["/w10/amd64/", "/w10/ARM64/", "/w11/amd64/", "/w11/ARM64/"].iter().any(|dir| rel.contains(dir));
            assert!(modern || !rel.contains('/') || rel.starts_with("guest-agent/"), "{rel}");
        }
    }

    #[test]
    fn a_missing_changed_or_escaping_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("NetKVM")).unwrap();
        fs::write(dir.path().join("NetKVM/netkvm.inf"), b"inf").unwrap();
        let sum = sha256(&dir.path().join("NetKVM/netkvm.inf")).unwrap();
        let good = format!("{sum}  NetKVM/netkvm.inf\n");
        assert_eq!(verify_in(&good, dir.path()), Ok(()));
        fs::write(dir.path().join("NetKVM/netkvm.inf"), b"changed").unwrap();
        assert!(verify_in(&good, dir.path()).unwrap_err().contains("was changed"));
        fs::remove_file(dir.path().join("NetKVM/netkvm.inf")).unwrap();
        assert!(verify_in(&good, dir.path()).unwrap_err().contains("is missing"));
        assert!(verify_in(&format!("{sum}  ../outside.inf\n"), dir.path()).unwrap_err().contains("unsafe"));
    }
}
