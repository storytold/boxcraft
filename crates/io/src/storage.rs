//! A new private directory is published before committing its inventory entry.
//! A retained spec.json permits recovery after a failed final inventory write.
use super::Error;
use boxcraft_model::{Disk, Library, Machine, MachineId};
use std::path::{Path, PathBuf};

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod disk_export;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotAction {
    Create,
    Restore,
    Delete,
}

#[derive(Debug)]
pub struct DiskLease {
    pub dir: PathBuf,
    pub image: PathBuf,
    pub efi: Option<(PathBuf, PathBuf)>,
    pub disk: Disk,
    /// The system disk is LUKS-encrypted QCOW2. Only start and `recrypt` take its passphrase.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub encrypted: bool,
    /// Validated data disk images in inventory order.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub data: Vec<PathBuf>,
    #[cfg(not(any(target_os = "windows", all(target_os = "macos", target_arch = "aarch64"))))]
    _lock: crate::Locked,
    // A plain handle: its duplicate keeps the lock after this lease is dropped.
    #[cfg(target_os = "windows")]
    hyperv_lock: std::fs::File,
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    apple_lock: std::fs::File,
    snapshots: Vec<String>,
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    stamp: platform::FileStamp,
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    spec_stamp: platform::FileStamp,
}

impl DiskLease {
    pub fn snapshots(&self) -> Result<Vec<String>, Error> {
        if self.efi.is_some() {
            return Err(Error::Disk(
                "Snapshots currently require BIOS. EFI variables cannot be rolled back independently.".into(),
            ));
        }
        Ok(self.snapshots.clone())
    }

    /// Export only the currently visible disk sectors, not its snapshot tree.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub fn export_disk(&self, destination: &Path) -> Result<DiskExport, Error> {
        disk_export::export(self, destination)
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub fn export_appliance(
        &self,
        config: &boxcraft_model::Definition,
        destination: &Path,
        mode: ApplianceExport,
    ) -> Result<PathBuf, Error> {
        disk_export::export_appliance(self, config, destination, mode)
    }

    pub fn snapshot(self, name: &str, action: SnapshotAction) -> Result<(), Error> {
        platform::snapshot(&self, name, action)
    }

    /// Save the powered-off disk as `name` and, in the same edit, delete the oldest automatic
    /// snapshots beyond `keep`. Returns the deleted names. Other snapshots are never deleted.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub fn auto_snapshot(self, name: &str, keep: usize) -> Result<Vec<String>, Error> {
        platform::auto_snapshot(&self, name, keep)
    }

    /// The renamed snapshot keeps its disk contents and moves to the end of the list.
    pub fn rename_snapshot(self, from: &str, to: &str) -> Result<(), Error> {
        platform::rename_snapshot(&self, from, to)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ApplianceExport {
    Ova,
    LooseOvf,
}

#[derive(serde::Serialize)]
pub struct DiskExport {
    pub image: PathBuf,
    pub format: &'static str,
}

pub const MAX_SNAPSHOTS: usize = 128;

/// A data disk image sits beside the system disk, so the machine folder's lease and Trash cover it.
pub fn data_image(dir: &Path, disk: MachineId) -> PathBuf {
    dir.join(format!("data-{disk}.qcow2"))
}

/// A passphrase is one line, so the CLI's pipe and the desktop's field accept the same ones.
pub fn check_passphrase(passphrase: &str) -> Result<(), Error> {
    if passphrase.is_empty() || passphrase.len() > 512 || passphrase.chars().any(char::is_control) {
        return Err(Error::Disk("Use a passphrase of 1 to 512 bytes on one line, without control characters".into()));
    }
    Ok(())
}

pub fn validate_name(name: &str) -> Result<(), Error> {
    if name.len() > 64
        || !name.starts_with(|c: char| c.is_ascii_alphabetic())
        || name.ends_with(' ')
        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b" ._-".contains(&c))
    {
        return Err(Error::Disk(
            "Use 1–64 ASCII letters, digits, dots, spaces, underscores or dashes. Start with a letter and end without a space.".into()
        ));
    }
    Ok(())
}

/// "Auto 2026-12-20 08.31.55": the only names automatic snapshots get, and the only ones pruning deletes.
pub fn is_automatic(name: &str) -> bool {
    name.len() == 24
        && name
            .bytes()
            .zip(*b"Auto 0000-00-00 00.00.00")
            .all(|(c, t)| if t == b'0' { c.is_ascii_digit() } else { c == t })
}

#[test]
fn a_passphrase_is_one_line_without_control_characters() {
    check_passphrase("correct horse battery staple").unwrap();
    for bad in ["", "two\nlines", "tab\there", &"x".repeat(513)] {
        assert!(check_passphrase(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn only_exact_timestamp_names_count_as_automatic() {
    assert!(is_automatic("Auto 2026-12-20 08.31.55"));
    validate_name("Auto 2026-12-20 08.31.55").unwrap();
    for name in
        ["Auto", "auto 2026-12-20 08.31.55", "Auto 2026-12-20 08.31.55 kept", "Auto 2026-12-20 08:31:55", "Before"]
    {
        assert!(!is_automatic(name), "{name}");
    }
}

pub struct VirtualBoxMetadata {
    pub name: String,
    pub cpus: u16,
    pub memory_mib: u32,
    pub firmware: boxcraft_model::Firmware,
}

pub struct RawAppliance {
    pub name: String,
    pub bytes: u64,
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    file: std::fs::File,
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    decoder: Option<Box<dyn std::io::Read + Send>>,
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    source_stamp: platform::FileStamp,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub use platform::apple_disk_busy;
#[cfg(target_os = "windows")]
pub use platform::disk_busy;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use platform::free_space;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use platform::{add_data_disk, allocate_encrypted, grow, is_encrypted, recrypt};
pub use platform::{
    allocate, copy_disk, directory, import_disk, lease, open_raw_appliance, open_standalone_disk, open_virtualbox,
    open_vmware, pending_clone,
};

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[path = "storage/apple.rs"]
mod platform;

#[cfg(target_os = "windows")]
#[path = "storage/windows.rs"]
mod platform;

#[cfg(not(any(
    target_os = "windows",
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
)))]
mod platform {
    use super::{DiskLease, Error, Library, Machine, MachineId, Path, PathBuf, SnapshotAction, validate_name};
    fn unsupported<T>() -> Result<T, Error> {
        Err(Error::Disk("Managed disks require a Linux x86-64 host".into()))
    }
    pub fn allocate(_: &Path, _: &Library, _: &Library, _: MachineId) -> Result<(), Error> {
        unsupported()
    }
    pub fn copy_disk(_: &Path, _: &Library, _: &Library, _: MachineId, _: &DiskLease) -> Result<(), Error> {
        unsupported()
    }
    pub fn open_virtualbox(_: &Path) -> Result<(super::RawAppliance, super::VirtualBoxMetadata), Error> {
        unsupported()
    }
    pub fn open_vmware(_: &Path) -> Result<(super::RawAppliance, super::VirtualBoxMetadata), Error> {
        unsupported()
    }
    pub fn open_standalone_disk(_: &Path) -> Result<super::RawAppliance, Error> {
        unsupported()
    }
    pub fn open_raw_appliance(_: &Path) -> Result<super::RawAppliance, Error> {
        unsupported()
    }
    pub fn import_disk(_: &Path, _: &Library, _: &Library, _: MachineId, _: super::RawAppliance) -> Result<(), Error> {
        unsupported()
    }
    pub fn directory(_: &Path, _: MachineId) -> Result<PathBuf, Error> {
        unsupported()
    }
    pub fn lease(_: &Path, _: &Machine) -> Result<DiskLease, Error> {
        unsupported()
    }
    pub fn pending_clone(_: &Path, _: MachineId) -> Result<(Machine, DiskLease), Error> {
        unsupported()
    }
    impl DiskLease {
        pub fn registered(&self) -> Result<(), Error> {
            unsupported()
        }

        pub fn trash_destination(&self) -> Result<PathBuf, Error> {
            unsupported()
        }

        pub fn move_to_trash(self) -> Result<PathBuf, Error> {
            unsupported()
        }
    }
    pub(super) fn snapshot(_: &DiskLease, name: &str, _: SnapshotAction) -> Result<(), Error> {
        validate_name(name)?;
        unsupported()
    }
    pub(super) fn rename_snapshot(_: &DiskLease, _: &str, to: &str) -> Result<(), Error> {
        validate_name(to)?;
        unsupported()
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod platform {
    use super::RawAppliance;
    use super::{
        Disk, DiskLease, Error, Library, MAX_SNAPSHOTS, Machine, MachineId, Path, PathBuf, SnapshotAction,
        validate_name,
    };
    use crate::appliance::raw;
    use boxcraft_model::{Firmware, firmware};
    use rustix::fs::{CWD, RenameFlags, SeekFrom, ioctl_ficlone, renameat_with, seek, statvfs};
    use rustix::io::Errno;
    use serde::{Deserialize, Serialize};
    use std::fs::{self, DirBuilder, File};
    use std::io::{Read, Seek, SeekFrom as IoSeekFrom, Write};
    use std::os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt};
    use std::process::{Command, Stdio};

    const GIB: u64 = 1024 * 1024 * 1024;
    const IMAGE: &str = "disk.qcow2";
    const SPEC: &str = "spec.json";
    const PENDING_CLONE: &str = "clone.pending.json";
    const VARS: &str = "vars.fd";
    const TPM_STATE: &str = "tpm";

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Spec {
        version: u32,
        machine: MachineId,
        disk: Disk,
        code: Option<String>,
    }

    pub fn directory(path: &Path, id: MachineId) -> Result<PathBuf, Error> {
        let mut root = std::path::absolute(path)?.into_os_string();
        root.push(".machines");
        let dir = PathBuf::from(root).join(id.to_string());
        for part in [dir.parent().expect("parent"), &dir] {
            match fs::symlink_metadata(part) {
                Ok(md) if md.is_dir() && md.mode() & 0o077 == 0 && md.uid() == rustix::process::geteuid().as_raw() => {}
                Ok(_) => {
                    return Err(Error::Disk(format!(
                        "Expected a private directory owned by you at {}",
                        part.display()
                    )));
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(dir)
    }

    pub(super) fn private_file(path: &Path) -> Result<File, Error> {
        let md = fs::symlink_metadata(path)?;
        if !md.is_file() || md.nlink() != 1 || md.uid() != rustix::process::geteuid().as_raw() {
            return Err(Error::Disk(format!("Expected a private regular file at {}", path.display())));
        }
        Ok(File::open(path)?)
    }

    // Internal snapshots replace the image inode. The lease is on spec.json,
    // which stays in place across the rename. Reject an intervening image edit.
    #[derive(Debug, PartialEq, Eq)]
    pub(super) struct FileStamp {
        device: u64,
        inode: u64,
        length: u64,
        changed: (i64, i64),
        modified: (i64, i64),
    }

    fn stamp(file: &File) -> Result<FileStamp, Error> {
        let md = file.metadata()?;
        Ok(FileStamp {
            device: md.dev(),
            inode: md.ino(),
            length: md.len(),
            changed: (md.ctime(), md.ctime_nsec()),
            modified: (md.mtime(), md.mtime_nsec()),
        })
    }

    pub(super) fn recheck(lease: &DiskLease) -> Result<(), Error> {
        if lease.spec_stamp != stamp(&private_file(&lease.dir.join(SPEC))?)?
            || lease.image != lease.dir.join(IMAGE)
            || inspect(&lease.image, &lease.disk)? != lease.snapshots
            || stamp(&private_file(&lease.image)?)? != lease.stamp
        {
            return Err(Error::Disk("Disk changed during the operation. Reload and retry.".into()));
        }
        Ok(())
    }

    pub(super) fn command(args: &[&str], image: &Path) -> Result<Vec<u8>, Error> {
        run(boxcraft_model::tools::command(boxcraft_model::tools::Tool::QemuImg).args(args).arg(image))
    }

    pub(super) fn run(cmd: &mut Command) -> Result<Vec<u8>, Error> {
        feed(cmd, None)
    }

    /// Run qemu-img with a passphrase on its standard input, read there by a secret object
    /// (`file=/dev/stdin`). It is never an argument, an environment variable or a file.
    fn feed(cmd: &mut Command, key: Option<&str>) -> Result<Vec<u8>, Error> {
        let mut child = cmd
            .stdin(if key.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::Disk(format!("Cannot start qemu-img ({e})")))?;
        if let (Some(mut pipe), Some(key)) = (child.stdin.take(), key) {
            // A qemu-img that failed early has closed the pipe. Its exit status reports that.
            let _ = pipe.write_all(key.as_bytes());
        }
        let out = child.wait_with_output()?;
        if !out.status.success() {
            let detail = String::from_utf8_lossy(&out.stderr);
            if detail.contains("Invalid password") {
                return Err(Error::Disk("Wrong passphrase. Nothing was changed.".into()));
            }
            return Err(Error::Disk(format!(
                "Disk busy or unavailable. {}",
                detail.trim().chars().take(400).collect::<String>()
            )));
        }
        Ok(out.stdout)
    }

    /// The QCOW2 header names the encryption method, so this needs no passphrase.
    fn encrypted(image: &Path) -> Result<bool, Error> {
        let mut header = [0; 36];
        private_file(image)?.read_exact(&mut header)?;
        match header[32..36] {
            [0, 0, 0, 0] => Ok(false),
            [0, 0, 0, 2] => Ok(true),
            _ => Err(Error::Disk("Unsupported disk encryption method".into())),
        }
    }

    pub fn is_encrypted(path: &Path, id: MachineId) -> Result<bool, Error> {
        encrypted(&directory(path, id)?.join(IMAGE))
    }

    /// An image name that opens an encrypted image with the secret object `secret`.
    fn keyed(image: &Path, secret: &str) -> Result<String, Error> {
        let filename = image.to_str().ok_or_else(|| Error::Disk("Use UTF-8 disk paths".into()))?;
        Ok(format!(
            "json:{}",
            serde_json::json!({"driver":"qcow2","file":{"driver":"file","filename":filename},"encrypt.key-secret":secret})
        ))
    }

    /// Encrypt (`new` only), decrypt (`old` only) or change the passphrase of a powered-off
    /// system disk. The work happens on a private file beside the image, which is compared with
    /// the original sector for sector and checked before a rename replaces it. spec.json and the
    /// inventory do not change. The replaced file's blocks are freed, not overwritten.
    pub fn recrypt(path: &Path, machine: &Machine, old: Option<&str>, new: Option<&str>) -> Result<(), Error> {
        new.map_or(Ok(()), super::check_passphrase)?;
        let lease = lease(path, machine)?;
        if lease.encrypted != old.is_some() || (old.is_none() && new.is_none()) {
            return Err(Error::Disk(
                if lease.encrypted {
                    "This disk is encrypted. Supply its passphrase."
                } else {
                    "This disk is not encrypted."
                }
                .into(),
            ));
        }
        if !lease.snapshots.is_empty() || !lease.data.is_empty() {
            return Err(Error::Disk(
                "Disk encryption covers one system disk without snapshots. Delete this disk's snapshots and remove its data disks first.".into(),
            ));
        }
        // The current passphrase travels on standard input. Only a change needs a second secret.
        // It is held in an unnamed, already deleted file in memory-backed /dev/shm that qemu-img
        // reads through this process's descriptor, so nothing is left behind if either is killed.
        let second = match (old, new) {
            (Some(_), Some(new)) => {
                let mut file = tempfile::tempfile_in("/dev/shm")?;
                file.write_all(new.as_bytes())?;
                Some(file)
            }
            _ => None,
        };
        let tool = |action: &str| {
            let mut cmd = boxcraft_model::tools::command(boxcraft_model::tools::Tool::QemuImg);
            cmd.arg(action)
                .arg("--object")
                .arg(format!("secret,id={},file=/dev/stdin", if old.is_some() { "old" } else { "new" }));
            if let Some(file) = &second {
                cmd.arg("--object").arg(format!(
                    "secret,id=new,file=/proc/{}/fd/{}",
                    std::process::id(),
                    std::os::fd::AsRawFd::as_raw_fd(file)
                ));
            }
            cmd
        };
        let plain =
            |image: &Path| image.to_str().map(str::to_owned).ok_or_else(|| Error::Disk("Use UTF-8 disk paths".into()));
        let source = if old.is_some() { keyed(&lease.image, "old")? } else { plain(&lease.image)? };
        let stage = if second.is_some() {
            // Same data and master key: add a keyslot for the new passphrase, then erase the old one.
            let stage = stage_snapshot(&lease)?;
            for (options, secret) in [
                ("encrypt.state=active,encrypt.new-secret=new", "old"),
                ("encrypt.state=inactive,encrypt.old-secret=old", "new"),
            ] {
                feed(tool("amend").args(["-f", "qcow2", "-o", options]).arg(keyed(stage.path(), secret)?), old)?;
            }
            stage
        } else {
            free_space(&lease.dir, fs::metadata(&lease.image)?.len().saturating_add(GIB))?;
            let stage = tempfile::Builder::new().prefix("encrypting-").tempfile_in(&lease.dir)?;
            let mut cmd = tool("convert");
            cmd.args(["-f", "qcow2", "-O", "qcow2"]);
            if new.is_some() {
                cmd.args(["-o", "encrypt.format=luks,encrypt.key-secret=new"]);
            }
            feed(cmd.arg(&source).arg(stage.path()), old.or(new))?;
            stage
        };
        stage.as_file().sync_all()?;
        let staged = if new.is_some() { keyed(stage.path(), "new")? } else { plain(stage.path())? };
        // Guest-visible sectors must be identical, read back with the passphrase that will be needed.
        feed(tool("compare").args(["-q", "-f", "qcow2", "-F", "qcow2", &source, &staged]), old.or(new))?;
        feed(tool("check").args(["-q", "-f", "qcow2", &staged]), old.or(new))?;
        if encrypted(stage.path())? != new.is_some() || !inspect(stage.path(), &lease.disk)?.is_empty() {
            return Err(Error::Disk("Unexpected result. Original disk preserved.".into()));
        }
        recheck(&lease)?;
        stage.persist(&lease.image).map_err(|e| e.error)?;
        File::open(&lease.dir)?.sync_all()?;
        Ok(())
    }

    fn inspect(image: &Path, disk: &Disk) -> Result<Vec<String>, Error> {
        // Reject non-standalone images before asking a provider to parse or follow references.
        let mut header = [0; 104];
        private_file(image)?.read_exact(&mut header)?;
        let count = u32::from_be_bytes(header[60..64].try_into().expect("snapshot count"));
        if count as usize > MAX_SNAPSHOTS
            || &header[..8] != b"QFI\xfb\x00\x00\x00\x03"
            || header[8..20] != [0; 12]
            || header[72..80] != [0; 8]
        {
            return Err(Error::Disk(
                "Expected a clean standalone QCOW2 v3 image without backing or external data files".into(),
            ));
        }
        // Never pass -U. The provider must reject an active writer even if BoxCraft exited.
        let output = command(&["info", "--output=json", "-f", "qcow2"], image)?;
        let data: serde_json::Value = serde_json::from_slice(&output)?;
        if data["virtual-size"].as_u64() != Some(u64::from(disk.gib) * GIB)
            || data.get("backing-filename").is_some()
            || data["format-specific"]["data"]["corrupt"] == true
        {
            return Err(Error::Disk("Unexpected virtual disk size, backing file or corruption flag".into()));
        }
        let mut snapshots = Vec::new();
        for row in data["snapshots"].as_array().into_iter().flatten() {
            let name = row["name"].as_str().unwrap_or_default();
            validate_name(name)?;
            // A snapshot of a running guest also holds memory, which offline tools leave alone.
            if !row["vm-state-size"].is_u64() || snapshots.len() >= MAX_SNAPSHOTS || snapshots.iter().any(|s| s == name)
            {
                return Err(Error::Disk("Unexpected snapshot metadata".into()));
            }
            snapshots.push(name.to_owned());
        }
        if snapshots.len() != count as usize {
            return Err(Error::Disk("Unexpected snapshot count".into()));
        }
        Ok(snapshots)
    }

    pub fn free_space(root: &Path, required: u64) -> Result<(), Error> {
        let stat = statvfs(root).map_err(std::io::Error::from)?;
        if stat.f_bavail.saturating_mul(stat.f_frsize) < required {
            return Err(Error::Disk(format!(
                "Free at least {} MiB on the library filesystem before this operation",
                required.div_ceil(1024 * 1024)
            )));
        }
        Ok(())
    }

    fn source_file(path: &Path) -> Result<File, Error> {
        use rustix::fs::{Mode, OFlags, open};
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let file = File::from(open(path, flags, Mode::empty()).map_err(std::io::Error::from)?);
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err(Error::Appliance("Choose a regular appliance file without links"));
        }
        Ok(file)
    }

    fn reject_structured_media(file: &mut File) -> Result<(), Error> {
        let mut magic = [0; 4];
        file.read_exact(&mut magic)?;
        file.seek(IoSeekFrom::Current(-4))?;
        if &magic == b"QFI\xfb" || &magic == b"KDMV" {
            return Err(Error::Appliance("The appliance declares raw media, but the disk appears to be a container"));
        }
        Ok(())
    }

    pub fn open_virtualbox(path: &Path) -> Result<(RawAppliance, super::VirtualBoxMetadata), Error> {
        use rustix::fs::{Mode, OFlags, open, openat};
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("vbox")) {
            return Err(Error::Appliance("Choose a local .vbox settings file"));
        }
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
        let dir = open(parent, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
            .map_err(std::io::Error::from)?;
        let read_owned = |name: &std::ffi::OsStr| -> Result<File, Error> {
            let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
            let file = File::from(openat(&dir, name, flags, Mode::empty()).map_err(std::io::Error::from)?);
            let meta = file.metadata()?;
            if !meta.is_file() || meta.nlink() != 1 || meta.uid() != rustix::process::geteuid().as_raw() {
                return Err(Error::Appliance("Choose a regular VirtualBox file you own, without links"));
            }
            Ok(file)
        };
        let name = path.file_name().ok_or(Error::Appliance("Choose a local .vbox settings file"))?;
        let mut descriptor = read_owned(name)?;
        let source = stamp(&descriptor)?;
        let vm = crate::appliance::vbox::read(&mut descriptor)?;
        if source != stamp(&descriptor)? {
            return Err(Error::Appliance("VirtualBox settings changed during import"));
        }
        // The parser permits only a plain basename; lookup stays on the same directory handle.
        let medium = read_owned(vm.file.as_ref())?;
        Ok((read_standalone(Path::new(&vm.file), medium)?, vm.settings))
    }

    /// The VMware counterpart of `open_virtualbox`, with the same file rules.
    pub fn open_vmware(path: &Path) -> Result<(RawAppliance, super::VirtualBoxMetadata), Error> {
        use rustix::fs::{AtFlags, Mode, OFlags, open, openat, statat};
        const CHOOSE: Error = Error::Appliance("Choose a local .vmx settings file");
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("vmx")) {
            return Err(CHOOSE);
        }
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
        let dir = open(parent, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
            .map_err(std::io::Error::from)?;
        let read_owned = |name: &std::ffi::OsStr| -> Result<File, Error> {
            // VMware keeps a NAME.lck entry beside a file it has open.
            let mut lock = name.to_owned();
            lock.push(".lck");
            if statat(&dir, &lock, AtFlags::SYMLINK_NOFOLLOW).is_ok() {
                return Err(Error::Appliance(
                    "VMware has this machine open (a .lck entry is beside it). Shut it down and close it in VMware first",
                ));
            }
            let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
            let file = File::from(openat(&dir, name, flags, Mode::empty()).map_err(std::io::Error::from)?);
            let meta = file.metadata()?;
            if !meta.is_file() || meta.nlink() != 1 || meta.uid() != rustix::process::geteuid().as_raw() {
                return Err(Error::Appliance("Choose a regular VMware file you own, without links"));
            }
            Ok(file)
        };
        let mut descriptor = read_owned(path.file_name().ok_or(CHOOSE)?)?;
        let source = stamp(&descriptor)?;
        let vm = crate::appliance::vmx::read(&mut descriptor)?;
        if source != stamp(&descriptor)? {
            return Err(Error::Appliance("VMware settings changed during import"));
        }
        // The parser permits only a plain basename; lookup stays on the same directory handle.
        let mut medium = read_owned(vm.file.as_ref())?;
        crate::appliance::vmx::check_disk(&mut medium)?;
        Ok((read_standalone(Path::new(&vm.file), medium)?, vm.settings))
    }

    pub fn open_standalone_disk(path: &Path) -> Result<RawAppliance, Error> {
        read_standalone(path, source_file(path)?)
    }

    fn read_standalone(path: &Path, file: File) -> Result<RawAppliance, Error> {
        let source_stamp = stamp(&file)?;
        let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default();
        let (bytes, decoder): (u64, Box<dyn Read + Send>) = if extension.eq_ignore_ascii_case("vdi") {
            let decoder = crate::appliance::vdi::Decoder::open(file.try_clone()?, source_stamp.length)?;
            (decoder.virtual_size(), Box::new(decoder))
        } else if extension.eq_ignore_ascii_case("vhd") {
            crate::appliance::vhd::open(file.try_clone()?, source_stamp.length)?
        } else if extension.eq_ignore_ascii_case("vmdk") {
            let decoder = crate::appliance::vmdk::Decoder::open_standalone(file.try_clone()?, source_stamp.length)?;
            (decoder.virtual_size(), Box::new(decoder))
        } else {
            return Err(Error::Appliance("Choose a standalone .vdi, .vhd or sparse .vmdk disk"));
        };
        if source_stamp != stamp(&file)? {
            return Err(Error::Disk("Source disk changed during import; no machine was registered".into()));
        }
        Ok(RawAppliance { name: "Imported virtual disk".into(), bytes, file, decoder: Some(decoder), source_stamp })
    }

    pub fn open_raw_appliance(path: &Path) -> Result<RawAppliance, Error> {
        let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default();
        let (mut file, desc, offset, stored, source_stamp) = if extension.eq_ignore_ascii_case("ova") {
            let mut file = source_file(path)?;
            let stamp = stamp(&file)?;
            let (desc, offset, stored) = raw::ova(&mut file)?;
            (file, desc, offset, stored, stamp)
        } else if extension.eq_ignore_ascii_case("ovf") {
            let desc = raw::read_descriptor(source_file(path)?)?;
            let file = source_file(&path.with_file_name(&desc.file))?;
            let stamp = stamp(&file)?;
            (file, desc, 0, stamp.length, stamp)
        } else {
            return Err(Error::Appliance("Choose an OVF or OVA file"));
        };
        raw::check_disk(&desc, stored)?;
        let (bytes, decoder): (u64, Option<Box<dyn Read + Send>>) = match desc.format {
            raw::Format::Raw => {
                file.seek(IoSeekFrom::Start(offset))?;
                reject_structured_media(&mut file)?;
                (stored, None)
            }
            raw::Format::StreamVmdk => {
                let decoder = crate::appliance::vmdk::Decoder::open(file.try_clone()?, offset, stored, desc.capacity)?;
                (decoder.virtual_size(), Some(Box::new(decoder)))
            }
        };
        if source_stamp != stamp(&file)? {
            return Err(Error::Disk("Appliance changed during import; no machine was registered".into()));
        }
        Ok(RawAppliance { name: desc.name, bytes, file, decoder, source_stamp })
    }

    enum Source<'a> {
        Empty,
        Clone(&'a DiskLease),
        Raw(RawAppliance),
        /// An empty disk encrypted with this passphrase.
        Keyed(&'a str),
    }

    pub fn import_disk(
        path: &Path,
        previous: &Library,
        next: &Library,
        id: MachineId,
        raw: RawAppliance,
    ) -> Result<(), Error> {
        publish(path, previous, next, id, Source::Raw(raw))
    }

    pub fn allocate(path: &Path, previous: &Library, next: &Library, id: MachineId) -> Result<(), Error> {
        publish(path, previous, next, id, Source::Empty)
    }

    pub fn allocate_encrypted(
        path: &Path,
        previous: &Library,
        next: &Library,
        id: MachineId,
        passphrase: &str,
    ) -> Result<(), Error> {
        super::check_passphrase(passphrase)?;
        publish(path, previous, next, id, Source::Keyed(passphrase))
    }

    pub fn copy_disk(
        path: &Path,
        previous: &Library,
        next: &Library,
        id: MachineId,
        source: &DiskLease,
    ) -> Result<(), Error> {
        publish(path, previous, next, id, Source::Clone(source))
    }

    fn make_image(parent: &Path, image: &Path, disk: &Disk, source: &mut Source<'_>) -> Result<(), Error> {
        let mut cmd = boxcraft_model::tools::command(boxcraft_model::tools::Tool::QemuImg);
        if let Source::Clone(source) = source {
            let size: serde_json::Value = serde_json::from_slice(&command(
                &["measure", "--output=json", "-f", "qcow2", "-O", "qcow2"],
                &source.image,
            )?)?;
            let required =
                size["required"].as_u64().ok_or_else(|| Error::Disk("Cannot measure the source disk".into()))?;
            free_space(parent, required.saturating_add(GIB))?;
            run(cmd.args(["convert", "-f", "qcow2", "-O", "qcow2"]).arg(&source.image).arg(image))?;
            // Check actual guest-visible sectors, not allocation or host metadata.
            run(boxcraft_model::tools::command(boxcraft_model::tools::Tool::QemuImg)
                .args(["compare", "-q", "-f", "qcow2", "-F", "qcow2"])
                .arg(&source.image)
                .arg(image))?;
        } else if let Source::Raw(source) = source {
            // Stage only raw guest-visible bytes. Compressed VMDK is decoded
            // in process, never passed to qemu-img or given external paths.
            free_space(parent, source.bytes.saturating_mul(2).saturating_add(GIB))?;
            let mut raw = tempfile::NamedTempFile::new_in(image.parent().expect("staging parent"))?;
            let before = stamp(&source.file)?;
            if before != source.source_stamp {
                return Err(Error::Disk("Appliance changed during import; no machine was registered".into()));
            }
            let copied = if let Some(decoder) = &mut source.decoder {
                let mut buffered = std::io::BufReader::with_capacity(1024 * 1024, decoder);
                std::io::copy(&mut buffered, raw.as_file_mut())?
            } else {
                std::io::copy(&mut (&mut source.file).take(source.bytes), raw.as_file_mut())?
            };
            if copied != source.bytes || before != stamp(&source.file)? {
                return Err(Error::Disk("Appliance changed during import; no machine was registered".into()));
            }
            raw.as_file_mut().rewind()?;
            if source.decoder.is_none() {
                reject_structured_media(raw.as_file_mut())?;
            }
            raw.as_file().sync_all()?;
            run(cmd.args(["convert", "-f", "raw", "-O", "qcow2"]).arg(raw.path()).arg(image))?;
            let capacity = u64::from(disk.gib) * GIB;
            if capacity < source.bytes {
                return Err(Error::Disk("The target capacity is smaller than the source appliance disk".into()));
            }
            if capacity > source.bytes {
                run(boxcraft_model::tools::command(boxcraft_model::tools::Tool::QemuImg)
                    .args(["resize", "-f", "qcow2"])
                    .arg(image)
                    .arg(capacity.to_string()))?;
            }
            run(boxcraft_model::tools::command(boxcraft_model::tools::Tool::QemuImg)
                .args(["compare", "-q", "-f", "raw", "-F", "qcow2"])
                .arg(raw.path())
                .arg(image))?;
            command(&["check", "-q", "-f", "qcow2"], image)?;
        } else {
            free_space(parent, GIB)?;
            let key = if let Source::Keyed(key) = source { Some(*key) } else { None };
            cmd.args(["create", "-q", "-f", "qcow2"]);
            if key.is_some() {
                cmd.args([
                    "--object",
                    "secret,id=new,file=/dev/stdin",
                    "-o",
                    "encrypt.format=luks,encrypt.key-secret=new",
                ]);
            }
            feed(cmd.arg(image).arg(format!("{}G", disk.gib)), key)?;
        }
        let file = private_file(image)?;
        file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        file.sync_all()?;
        if !inspect(image, disk)?.is_empty() {
            return Err(Error::Disk("Unexpected snapshots on the new disk".into()));
        }
        Ok(())
    }

    // Image conversion and verification can take minutes. Writers that ignore
    // BoxCraft's advisory lock may have replaced the inventory in that time.
    fn commit_volume(
        path: &Path,
        previous: &Library,
        next: &Library,
        prepare: impl FnOnce() -> Result<(), Error>,
    ) -> Result<(), Error> {
        crate::save_prepared(path, previous, next, || {
            prepare()?;
            if crate::load(path)? != *previous {
                return Err(Error::Conflict);
            }
            Ok(())
        })
    }

    fn clear_pending(dir: &Path) -> Result<(), Error> {
        match fs::remove_file(dir.join(PENDING_CLONE)) {
            Ok(()) => File::open(dir)?.sync_all()?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    impl DiskLease {
        /// Retire a clone record left behind after a successful inventory rename.
        /// The caller must first verify this disk is registered in the current inventory.
        pub fn registered(&self) -> Result<(), Error> {
            if self.spec_stamp != stamp(&private_file(&self.dir.join(SPEC))?)? {
                return Err(Error::Disk("Disk metadata changed during registration.".into()));
            }
            clear_pending(&self.dir)
        }

        /// Only directories with BoxCraft-owned managed entries can be moved.
        pub fn trash_destination(&self) -> Result<PathBuf, Error> {
            use std::os::unix::fs::FileTypeExt;
            let owner = rustix::process::geteuid().as_raw();
            let parent = self.dir.parent().expect("managed disk parent");
            for path in [parent, self.dir.as_path()] {
                let meta = fs::symlink_metadata(path)?;
                if !meta.is_dir() || meta.mode() & 0o077 != 0 || meta.uid() != owner {
                    return Err(Error::Disk("Expected the original private managed disk directory".into()));
                }
            }
            // Never collect arbitrary files or follow a link. A PID file,
            // even a stale one, requires separate stopped-state verification.
            for result in fs::read_dir(&self.dir)? {
                let entry = result?;
                let meta = fs::symlink_metadata(entry.path())?;
                let kind_ok = match entry.file_name().to_str() {
                    Some(
                        IMAGE | SPEC | PENDING_CLONE | "runtime.json" | "install.log" | "startup.lock" | "console.lock"
                        | "command.lock" | "agent.lock" | "boxcraft.log" | "boxcraft.log.1" | "serial.log"
                        | "serial.log.1",
                    ) => meta.is_file(),
                    Some(VARS) if self.efi.is_some() => meta.is_file(),
                    Some(_) if self.data.contains(&entry.path()) => meta.is_file(),
                    Some("display" | "display2" | "monitor" | "commands" | "agent" | "tpm.sock" | "serial") => {
                        meta.file_type().is_socket()
                    }
                    // Recorded traffic stays with the machine.
                    Some("captures") => meta.is_dir(),
                    // The serial log helper's pipe; nothing is queued in it once QEMU has stopped.
                    Some("serial.fifo") => meta.file_type().is_fifo(),
                    // swtpm's state folder travels with the disk it belongs to.
                    Some(TPM_STATE) => meta.is_dir(),
                    _ => false,
                };
                if !kind_ok || meta.uid() != owner || (meta.nlink() != 1 && !meta.is_dir()) {
                    return Err(Error::Disk(
                        "Unexpected files or session state. The managed disk was not moved.".into(),
                    ));
                }
            }
            recheck(self)?;
            let trash = self.dir.with_extension("trash");
            match fs::symlink_metadata(&trash) {
                Ok(_) => Err(Error::Disk(format!("The Trash destination already exists: {}", trash.display()))),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(trash),
                Err(error) => Err(error.into()),
            }
        }

        /// Move existing files by an atomic, non-replacing rename. The disk
        /// lease stays live until the move finishes; neither endpoint is deleted.
        pub fn move_to_trash(self) -> Result<PathBuf, Error> {
            let trash = self.trash_destination()?;
            renameat_with(CWD, &self.dir, CWD, &trash, RenameFlags::NOREPLACE).map_err(std::io::Error::from)?;
            Ok(trash)
        }
    }

    /// An interrupted clone has no pre-existing diskless definition. Read its
    /// exact target under the same lease as the image before adding it back.
    pub fn pending_clone(path: &Path, id: MachineId) -> Result<(Machine, DiskLease), Error> {
        let dir = directory(path, id)?;
        let marker = dir.join(PENDING_CLONE);
        let read = || -> Result<Machine, Error> {
            let file = private_file(&marker)?;
            if file.metadata()?.len() > 4096 {
                return Err(Error::Disk("Oversized clone metadata".into()));
            }
            Ok(serde_json::from_reader(file)?)
        };
        let machine = read()?;
        if machine.id != id
            || machine.disk.is_none()
            || !machine.forwards.is_empty()
            || !machine.shares.is_empty()
            || !machine.data_disks.is_empty()
        {
            return Err(Error::Disk("Invalid pending clone identity or settings".into()));
        }
        machine.config.validate()?;
        let pending = lease(path, &machine)?;
        if machine != read()? || !pending.snapshots.is_empty() {
            return Err(Error::Disk("Pending clone changed. Reload before recovery.".into()));
        }
        command(&["check", "-q", "-f", "qcow2"], &pending.image)?;
        Ok((machine, pending))
    }

    fn publish(
        path: &Path,
        previous: &Library,
        next: &Library,
        id: MachineId,
        mut source: Source<'_>,
    ) -> Result<(), Error> {
        let machine =
            next.machines.iter().find(|m| m.id == id).ok_or_else(|| Error::Disk("Missing target machine".into()))?;
        let disk = machine.disk.clone().ok_or_else(|| Error::Disk("Missing disk".into()))?;
        let dir = directory(path, id)?;
        let parent = dir.parent().expect("parent");
        let pair = if let Source::Clone(source) = &source {
            source.efi.clone()
        } else if disk.firmware == Firmware::Uefi {
            let pair = firmware::pick().map_err(Error::Disk)?;
            Some((pair.code, pair.vars))
        } else {
            None
        };
        let pending_registration = matches!(source, Source::Clone(_) | Source::Raw(_));
        let mut published = false;
        let result = commit_volume(path, previous, next, || {
            if dir.try_exists()? {
                return Err(Error::Disk(format!(
                    "Existing disk files at {}. Recover the pending allocation before retrying.",
                    dir.display()
                )));
            }
            if !parent.try_exists()? {
                DirBuilder::new().mode(0o700).create(parent)?;
            }
            let stage = tempfile::Builder::new()
                .prefix("allocating-")
                .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
                .tempdir_in(parent)?;
            let image = stage.path().join(IMAGE);
            make_image(parent, &image, &disk, &mut source)?;
            if let Some((_, template)) = &pair {
                // The private copy is always raw: a clone's source already is, and a qcow2
                // template is converted once so QEMU never has to probe a guest-writable file.
                let target = stage.path().join(VARS);
                let mut vars = File::options().create_new(true).write(true).mode(0o600).open(&target)?;
                match (&source, firmware::image(template)?) {
                    (Source::Clone(_), _) | (_, (firmware::Format::Raw, _)) => {
                        std::io::copy(&mut File::open(template)?, &mut vars)?;
                    }
                    (_, (firmware::Format::Qcow2, size)) => {
                        vars.set_len(size)?;
                        run(boxcraft_model::tools::command(boxcraft_model::tools::Tool::QemuImg)
                            .args(["convert", "-n", "-f", "qcow2", "-O", "raw"])
                            .arg(template)
                            .arg(&target))?;
                    }
                }
                vars.sync_all()?;
            }
            let spec =
                Spec { version: 1, machine: id, disk, code: pair.map(|(code, _)| code.to_string_lossy().into_owned()) };
            let mut file = File::options().create_new(true).write(true).mode(0o600).open(stage.path().join(SPEC))?;
            file.write_all(&serde_json::to_vec_pretty(&spec)?)?;
            file.sync_all()?;
            if let Source::Clone(source) = &source {
                recheck(source)?;
            }
            if pending_registration {
                let mut marker =
                    File::options().create_new(true).write(true).mode(0o600).open(stage.path().join(PENDING_CLONE))?;
                marker.write_all(&serde_json::to_vec(machine)?)?;
                marker.sync_all()?;
            }
            File::open(stage.path())?.sync_all()?;
            renameat_with(CWD, stage.path(), CWD, &dir, RenameFlags::NOREPLACE).map_err(std::io::Error::from)?;
            let _ = stage.keep();
            published = true;
            File::open(parent)?.sync_all()?;
            Ok(())
        });
        if published {
            if let Err(error) = result {
                return Err(Error::Disk(format!(
                    "{error} Disk files kept for {id}. Reload the library. If the disk is missing, use disk {id} --recover."
                )));
            }
            if pending_registration {
                // A crash here leaves a harmless marker. Clear it at the next
                // verified edit before a definition can be removed or changed.
                let _ = clear_pending(&dir);
            }
        }
        result
    }

    pub fn lease(path: &Path, machine: &Machine) -> Result<DiskLease, Error> {
        lease_or_grow(path, machine, None)
    }

    /// With `grow_from`, the machine carries the target capacity. Accept a disk
    /// still at the old capacity, or one an interrupted run left partly grown.
    fn lease_or_grow(path: &Path, machine: &Machine, grow_from: Option<u32>) -> Result<DiskLease, Error> {
        let dir = directory(path, machine.id)?;
        let image = dir.join(IMAGE);
        let lock = private_file(&dir.join(SPEC))?;
        let lock = crate::Locked::try_new(lock).map_err(|e| {
            if e.kind() == std::io::ErrorKind::WouldBlock {
                Error::Disk("This disk is already in use".into())
            } else {
                Error::File(e)
            }
        })?;
        if machine.disk.is_none() && dir.join(PENDING_CLONE).try_exists()? {
            return Err(Error::Disk("The pending clone's machine ID is already used by another definition.".into()));
        }
        if lock.0.metadata()?.len() > 4096 {
            return Err(Error::Disk("Oversized disk metadata".into()));
        }
        let spec_stamp = stamp(&lock.0)?;
        let spec: Spec = serde_json::from_reader(&lock.0)?;
        let known =
            |disk: &Disk| *disk == spec.disk || grow_from.is_some_and(|gib| Disk { gib, ..disk.clone() } == spec.disk);
        if spec.version != 1 || spec.machine != machine.id {
            return Err(Error::Disk("Disk identity does not match the library".into()));
        }
        if let Some(disk) = machine.disk.as_ref().filter(|disk| !known(disk)) {
            // grow() records its target here before the inventory. Fail closed until it finishes.
            if spec.disk.gib > grow_from.unwrap_or(disk.gib)
                && (Disk { gib: spec.disk.gib, ..disk.clone() }) == spec.disk
            {
                return Err(Error::Disk(format!(
                    "A resize of this disk to {0} GiB was interrupted. Resize it to {0} GiB again to finish.",
                    spec.disk.gib
                )));
            }
            return Err(Error::Disk("Disk identity does not match the library".into()));
        }
        let mut expected = machine.clone();
        expected.config.disk_gib = if grow_from.is_some() { spec.disk.gib } else { expected.config.disk_gib };
        expected.disk = Some(spec.disk.clone());
        expected.validate_disk()?;
        let efi = match (spec.disk.firmware, spec.code) {
            (Firmware::Bios, None) => None,
            (Firmware::Uefi, Some(code)) => {
                let vars = dir.join(VARS);
                let pair = firmware::pairs()
                    .map_err(Error::Disk)?
                    .into_iter()
                    .find(|pair| pair.code == Path::new(&code))
                    .ok_or_else(|| {
                        Error::Disk(format!(
                            "This disk was created with the UEFI firmware {code}, which is missing or no longer a \
                             usable pair. Restore it, or set {} and {} to that code file and its variables file.",
                            firmware::CODE_ENV,
                            firmware::VARS_ENV
                        ))
                    })?;
                if private_file(&vars)?.metadata()?.len() != firmware::image(&pair.vars)?.1 {
                    return Err(Error::Disk("Incorrect UEFI variable storage size".into()));
                }
                Some((code.into(), vars))
            }
            _ => return Err(Error::Disk("Disk and firmware mismatch".into())),
        };
        let stamp = stamp(&private_file(&image)?)?;
        let mut disk = spec.disk;
        let snapshots = match (inspect(&image, &disk), grow_from) {
            // An interrupted grow recorded its target before replacing the image.
            (Err(_), Some(gib)) if gib != disk.gib => {
                disk.gib = gib;
                inspect(&image, &disk)?
            }
            (result, _) => result?,
        };
        let encrypted = encrypted(&image)?;
        // Checking an encrypted image needs its passphrase. Recovery then relies on the inspection above.
        if machine.disk.is_none() && !encrypted {
            command(&["check", "-q", "-f", "qcow2"], &image)?;
        }
        let mut data = Vec::new();
        for extra in &machine.data_disks {
            let path = super::data_image(&dir, extra.id);
            let found = inspect(&path, &Disk { id: extra.id, gib: extra.gib, ..disk.clone() })
                .map_err(|e| Error::Disk(format!("Data disk {} is unavailable. {e}", extra.id)))?;
            // Snapshots cover the system disk only.
            if !found.is_empty() {
                return Err(Error::Disk(format!("Data disk {} has unexpected snapshots", extra.id)));
            }
            data.push(path);
        }
        Ok(DiskLease { dir, image, disk, encrypted, data, efi, _lock: lock, snapshots, stamp, spec_stamp })
    }

    /// Create the empty image for the last data disk `next` records, beside the system disk and under
    /// its lease. The image is staged, checked and published without replacing a file, then the
    /// inventory is committed. A failed commit removes the new, still unused image.
    pub fn add_data_disk(path: &Path, previous: &Library, next: &Library, id: MachineId) -> Result<(), Error> {
        let find = |library: &'_ Library| library.machines.iter().find(|m| m.id == id).cloned();
        let (Some(before), Some(new)) = (find(previous), find(next).and_then(|m| m.data_disks.last().cloned())) else {
            return Err(Error::Disk("Missing disk".into()));
        };
        let mut created = None;
        let result = commit_volume(path, previous, next, || {
            let lease = lease(path, &before)?;
            free_space(&lease.dir, GIB)?;
            let stage = tempfile::Builder::new().prefix("allocating-").tempfile_in(&lease.dir)?;
            run(boxcraft_model::tools::command(boxcraft_model::tools::Tool::QemuImg)
                .args(["create", "-q", "-f", "qcow2"])
                .arg(stage.path())
                .arg(format!("{}G", new.gib)))?;
            let file = private_file(stage.path())?;
            file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
            file.sync_all()?;
            if !inspect(stage.path(), &Disk { id: new.id, gib: new.gib, ..lease.disk.clone() })?.is_empty() {
                return Err(Error::Disk("Unexpected snapshots on the new disk".into()));
            }
            recheck(&lease)?;
            let image = super::data_image(&lease.dir, new.id);
            stage.persist_noclobber(&image).map_err(|e| e.error)?;
            created = Some(image);
            File::open(&lease.dir)?.sync_all()?;
            Ok(())
        });
        if let (Err(_), Some(image)) = (&result, created) {
            // No inventory names the new image and no guest has written to it.
            let _ = fs::remove_file(image);
        }
        result
    }

    /// Grow a powered-off disk to the capacity `next` records. spec.json takes
    /// the target first and is the journal: until the inventory agrees, every
    /// other lease fails closed and repeating this request finishes the work.
    pub fn grow(path: &Path, previous: &Library, next: &Library, id: MachineId) -> Result<(), Error> {
        let (Some(from), Some(machine)) = (
            previous.machines.iter().find(|m| m.id == id).and_then(|m| m.disk.as_ref()),
            next.machines.iter().find(|m| m.id == id),
        ) else {
            return Err(Error::Disk("Missing disk".into()));
        };
        let target = machine.disk.clone().ok_or_else(|| Error::Disk("Missing disk".into()))?;
        let mut published = false;
        let result = commit_volume(path, previous, next, || {
            let lease = lease_or_grow(path, machine, Some(from.gib))?;
            if lease.disk == target {
                published = true; // an earlier run stopped just before the inventory commit
                return Ok(());
            }
            if !lease.snapshots.is_empty() {
                // Restoring an older snapshot would bring back the smaller capacity.
                return Err(Error::Disk("Delete this disk's snapshots before resizing it".into()));
            }
            // As with snapshots, edit and check a private copy, then replace the image.
            let stage = stage_snapshot(&lease)?;
            inspect(stage.path(), &lease.disk)?;
            run(boxcraft_model::tools::command(boxcraft_model::tools::Tool::QemuImg)
                .args(["resize", "-q", "-f", "qcow2"])
                .arg(stage.path())
                .arg(format!("{}G", target.gib)))?;
            stage.as_file().sync_all()?;
            if !inspect(stage.path(), &target)?.is_empty() {
                return Err(Error::Disk("Unexpected snapshot result. Original disk preserved.".into()));
            }
            command(&["check", "-q", "-f", "qcow2"], stage.path())?;
            recheck(&lease)?;
            let spec = Spec {
                version: 1,
                machine: id,
                disk: target.clone(),
                code: lease.efi.as_ref().map(|(code, _)| code.to_string_lossy().into_owned()),
            };
            let mut journal = tempfile::Builder::new().prefix("spec-").tempfile_in(&lease.dir)?;
            journal.write_all(&serde_json::to_vec_pretty(&spec)?)?;
            journal.as_file().sync_all()?;
            // The lease locks the old spec.json inode. Lock its replacement before it takes the name.
            let _relock = crate::Locked::try_new(journal.as_file().try_clone()?)?;
            journal.persist(lease.dir.join(SPEC)).map_err(|e| e.error)?;
            published = true;
            stage.persist(&lease.image).map_err(|e| e.error)?;
            File::open(&lease.dir)?.sync_all()?;
            Ok(())
        });
        match result {
            Err(error) if published => Err(Error::Disk(format!(
                "{error} The resize is unfinished and the disk stays locked. Reload, then resize it to {} GiB again.",
                target.gib
            ))),
            result => result,
        }
    }

    /// Visit allocated data ranges without retaining an unbounded extent list.
    fn extents(src: &File, length: u64, mut visit: impl FnMut(u64, u64) -> Result<(), Error>) -> Result<u64, Error> {
        let mut offset = 0;
        let mut total = 0;
        while offset < length {
            let start = match seek(src, SeekFrom::Data(offset)) {
                Ok(data) => data,
                Err(Errno::NXIO) => break, // trailing hole
                Err(e) => return Err(Error::Disk(format!("Cannot locate sparse image data ({e})"))),
            };
            let end = seek(src, SeekFrom::Hole(start))
                .map_err(|e| Error::Disk(format!("Cannot locate sparse image holes ({e})")))?;
            if start < offset || end <= start || end > length {
                return Err(Error::Disk("Invalid or changing disk extent".into()));
            }
            visit(start, end)?;
            total += end - start;
            offset = end;
        }
        Ok(total)
    }

    fn sparse_copy(dir: &Path, src: &File, dst: &File) -> Result<(), Error> {
        let length = src.metadata()?.len();
        let size = extents(src, length, |_, _| Ok(()))?;
        free_space(dir, size.saturating_add(GIB))?;
        dst.set_len(0)?;
        dst.set_len(length)?;
        let mut buf = vec![0; 256 * 1024];
        let mut remaining = size;
        extents(src, length, |mut start, end| {
            remaining = remaining
                .checked_sub(end - start)
                .ok_or_else(|| Error::Disk("Disk changed during snapshot preparation".into()))?;
            while start < end {
                let count = (end - start).min(buf.len() as u64) as usize;
                let block = &mut buf[..count];
                src.read_exact_at(block, start)?;
                // Some filesystems report holes as data. Retain zero ranges
                // as holes even when the extent map is conservative.
                if block.iter().any(|&b| b != 0) {
                    dst.write_all_at(block, start)?;
                }
                start += count as u64;
            }
            Ok(())
        })?;
        if remaining != 0 {
            return Err(Error::Disk("Disk changed during snapshot preparation".into()));
        }
        Ok(())
    }

    fn stage_snapshot(lease: &DiskLease) -> Result<tempfile::NamedTempFile, Error> {
        free_space(&lease.dir, GIB)?;
        let src = private_file(&lease.image)?;
        if stamp(&src)? != lease.stamp {
            return Err(Error::Disk("Disk changed before snapshot preparation. Reload and retry.".into()));
        }
        let stage = tempfile::Builder::new().prefix("snapshot-").tempfile_in(&lease.dir)?;
        match ioctl_ficlone(stage.as_file(), &src) {
            Ok(()) => {}
            Err(Errno::NOTSUP | Errno::NOTTY | Errno::INVAL | Errno::XDEV | Errno::NOSYS) => {
                sparse_copy(&lease.dir, &src, stage.as_file())?;
            }
            Err(e) => return Err(std::io::Error::from(e).into()),
        }
        Ok(stage)
    }

    pub(super) fn snapshot(lease: &DiskLease, name: &str, action: SnapshotAction) -> Result<(), Error> {
        validate_name(name)?;
        let mut names = lease.snapshots()?;
        let exists = names.iter().any(|n| n == name);
        let flag = match action {
            SnapshotAction::Create if exists => {
                return Err(Error::Disk("A snapshot with this name already exists".into()));
            }
            SnapshotAction::Create => {
                if names.len() >= MAX_SNAPSHOTS {
                    return Err(Error::Disk("Snapshot limit reached".into()));
                }
                names.push(name.to_owned());
                "-c"
            }
            _ if !exists => return Err(Error::Disk("Snapshot not found".into())),
            SnapshotAction::Restore => "-a",
            SnapshotAction::Delete => {
                names.retain(|s| s != name);
                "-d"
            }
        };
        edit_snapshots(lease, names, &[(flag, name)])
    }

    pub(super) fn auto_snapshot(lease: &DiskLease, name: &str, keep: usize) -> Result<Vec<String>, Error> {
        validate_name(name)?;
        let mut names = lease.snapshots()?;
        if names.iter().any(|n| n == name) {
            return Err(Error::Disk("A snapshot with this name already exists".into()));
        }
        names.push(name.to_owned());
        // The timestamp names sort by age.
        let mut automatic: Vec<String> = names.iter().filter(|n| super::is_automatic(n)).cloned().collect();
        automatic.sort_unstable();
        automatic.truncate(automatic.len().saturating_sub(keep.max(1)));
        names.retain(|n| !automatic.contains(n));
        if names.len() > MAX_SNAPSHOTS {
            return Err(Error::Disk("Snapshot limit reached".into()));
        }
        let mut steps = vec![("-c", name)];
        steps.extend(automatic.iter().map(|old| ("-d", old.as_str())));
        edit_snapshots(lease, names, &steps)?;
        Ok(automatic)
    }

    pub(super) fn rename_snapshot(lease: &DiskLease, from: &str, to: &str) -> Result<(), Error> {
        // validate_name rejects ':', so the parked current disk cannot collide with a user's name.
        const PARK: &str = "boxcraft:rename";
        validate_name(to)?;
        let mut names = lease.snapshots()?;
        if names.iter().any(|n| n == to) {
            return Err(Error::Disk("A snapshot with this name already exists".into()));
        }
        // Saving the point again keeps its disk but would silently drop a running guest's memory.
        let info: serde_json::Value =
            serde_json::from_slice(&command(&["info", "--output=json", "-f", "qcow2"], &lease.image)?)?;
        if info["snapshots"].as_array().into_iter().flatten().any(|s| s["name"] == from && s["vm-state-size"] != 0) {
            return Err(Error::Disk(
                "This snapshot holds memory, which renaming would discard. Take a new snapshot instead.".into(),
            ));
        }
        let old = names.iter_mut().find(|n| *n == from).ok_or_else(|| Error::Disk("Snapshot not found".into()))?;
        *old = to.to_owned();
        // qemu-img cannot rename an internal snapshot. On the staged copy, park the current disk,
        // save the old point again under the new name, then put the current disk back.
        let steps = [("-c", PARK), ("-a", from), ("-c", to), ("-d", from), ("-a", PARK), ("-d", PARK)];
        edit_snapshots(lease, names, &steps)
    }

    /// Run qemu-img snapshot steps on a private copy and publish it only when `names` is the result.
    fn edit_snapshots(lease: &DiskLease, mut names: Vec<String>, steps: &[(&str, &str)]) -> Result<(), Error> {
        // Never run an in-place snapshot operation on the published image.
        // Keep the metadata lease through validation, replacement and flush.
        let stage = stage_snapshot(lease)?;
        if inspect(stage.path(), &lease.disk)? != lease.snapshots {
            return Err(Error::Disk("Snapshot list changed. Original disk preserved.".into()));
        }
        for (flag, name) in steps {
            command(&["snapshot", "-f", "qcow2", flag, name], stage.path())?;
        }
        stage.as_file().sync_all()?;
        let mut actual = inspect(stage.path(), &lease.disk)?;
        names.sort_unstable();
        actual.sort_unstable();
        if actual != names {
            return Err(Error::Disk("Unexpected snapshot result. Original disk preserved.".into()));
        }
        command(&["check", "-q", "-f", "qcow2"], stage.path())?;
        recheck(lease)?;
        stage.persist(&lease.image).map_err(|e| e.error)?;
        File::open(&lease.dir).and_then(|dir| dir.sync_all()).map_err(|e| {
            Error::Disk(format!("Snapshot edit published but directory flush failed ({e}). Refresh before retrying."))
        })
    }

    #[cfg(test)]
    mod tests {
        use super::{Error, FileExt, GIB, Library, Machine, MachineId, MetadataExt, commit_volume, fs, sparse_copy};
        use boxcraft_model::Definition;

        #[test]
        fn external_inventory_change_after_directory_publication_survives() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("lab.json");
            let external = temp.path().join("external.json");
            let before = Library::default();
            let changed = Library {
                machines: vec![Machine {
                    id: MachineId::new_v4(),
                    config: Definition { name: "Other".into(), ..Default::default() },
                    disk: None,
                    forwards: vec![],
                    shares: vec![],
                    data_disks: vec![],
                    created: None,
                }],
            };
            crate::save(&path, &before, &before).unwrap();
            crate::save(&external, &before, &changed).unwrap();
            let stage = tempfile::tempdir_in(temp.path()).unwrap();
            fs::write(stage.path().join("spec.json"), b"pending").unwrap();
            let published = temp.path().join("published");
            let result = commit_volume(&path, &before, &before, || {
                fs::rename(stage.path(), &published)?;
                // A non-BoxCraft writer ignores the advisory inventory lock.
                fs::rename(&external, &path)?;
                Ok(())
            });
            assert!(matches!(result, Err(Error::Conflict)));
            assert_eq!(crate::load(&path).unwrap(), changed);
            assert_eq!(fs::read(published.join("spec.json")).unwrap(), b"pending");
            crate::save(&path, &changed, &changed).unwrap(); // the inventory lock was released
        }

        #[test]
        #[ignore = "requires a local sparse filesystem with SEEK_DATA and 1 GiB free"]
        fn fallback_preserves_holes_and_data_at_distant_offsets() {
            let temp = tempfile::tempdir().unwrap();
            let src = tempfile::tempfile_in(temp.path()).unwrap();
            let dst = tempfile::tempfile_in(temp.path()).unwrap();
            src.set_len(2 * GIB).unwrap();
            let offsets = [0, 256 * 1024 - 1, GIB + 137, 2 * GIB - 1024 * 1024];
            for at in offsets {
                src.write_all_at(b"marker", at).unwrap();
            }
            sparse_copy(temp.path(), &src, &dst).unwrap();
            let md = dst.metadata().unwrap();
            assert_eq!(md.len(), 2 * GIB);
            assert!(md.blocks() * 512 < 4 * 1024 * 1024);
            let mut bytes = [0; 6];
            for at in offsets {
                dst.read_exact_at(&mut bytes, at).unwrap();
                assert_eq!(&bytes, b"marker");
            }
            for at in [GIB, 2 * GIB - 6] {
                dst.read_exact_at(&mut bytes, at).unwrap();
                assert_eq!(bytes, [0; 6]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::validate_name;

    #[test]
    fn names_cannot_be_snapshot_numbers_or_option_flags() {
        for value in ["", " ", "1", "-a", "a/b", "lab\n", "hello ", "x:port", "á", "&", "..", &"a".repeat(65)] {
            assert!(validate_name(value).is_err(), "{value:?}");
        }
        assert!(validate_name("Before update 2.0-final_2").is_ok());
        assert!(validate_name(&"a".repeat(64)).is_ok());
    }
}
