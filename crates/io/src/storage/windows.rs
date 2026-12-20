//! Hyper-V storage uses one owned dynamically expanding VHDX and its identity file.
use super::{Disk, DiskLease, Error, Library, Machine, MachineId, Path, PathBuf, RawAppliance, SnapshotAction};
use boxcraft_model::{Architecture, Firmware};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};

const IMAGE: &str = "disk.vhdx";
const SPEC: &str = "hyperv-disk.json";
const SIGNATURE: &[u8; 8] = b"vhdxfile";
const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    version: u8,
    machine: MachineId,
    disk: Disk,
}

fn disk_error(message: &str) -> Error {
    Error::Disk(message.into())
}

fn supported(disk: &Disk) -> bool {
    matches!(
        (disk.architecture, disk.firmware),
        (Architecture::X86, Firmware::Bios) | (Architecture::X86_64, Firmware::Bios | Firmware::Uefi)
    )
}

// shortcut: no owner or ACL check. The directories inherit the permissions of the library's
// folder, so keep the library in a private folder. Add an ACL check for shared computers.
pub fn directory(path: &Path, id: MachineId) -> Result<PathBuf, Error> {
    let mut root = std::path::absolute(path)?.into_os_string();
    root.push(".machines");
    let root = PathBuf::from(root);
    let dir = root.join(id.to_string());
    for part in [&root, &dir] {
        match fs::symlink_metadata(part) {
            // Links and junctions are not directories here.
            Ok(md) if md.is_dir() => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
            Ok(_) => return Err(disk_error("Expected real BoxCraft machine directories")),
        }
    }
    Ok(dir)
}

fn owned_file(path: &Path) -> Result<File, Error> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(disk_error("Expected a regular BoxCraft disk file"));
    }
    Ok(File::open(path)?)
}

/// Hyper-V writes the image itself, so the file is one its own tools accept.
fn new_vhdx(image: &Path, bytes: u64) -> Result<(), Error> {
    use std::os::windows::process::CommandExt;
    let root = std::env::var_os("SystemRoot").ok_or_else(|| disk_error("SystemRoot is unavailable"))?;
    let output = std::process::Command::new(PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        // The path and size travel as data, never as PowerShell code.
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg("$ErrorActionPreference = 'Stop'; Import-Module Hyper-V; $null = New-VHD -Path $env:BOXCRAFT_VHDX -SizeBytes ([uint64]$env:BOXCRAFT_BYTES) -Dynamic")
        .env("BOXCRAFT_VHDX", image)
        .env("BOXCRAFT_BYTES", bytes.to_string())
        .stdin(std::process::Stdio::null())
        .output()?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let reason = detail.lines().find(|line| !line.trim().is_empty()).unwrap_or("no reason given");
        return Err(Error::Disk(format!(
            "Hyper-V could not create the disk: {}",
            reason.chars().take(220).collect::<String>()
        )));
    }
    Ok(())
}

pub fn allocate(path: &Path, previous: &Library, next: &Library, id: MachineId) -> Result<(), Error> {
    allocate_with(path, previous, next, id, new_vhdx)
}

fn allocate_with(
    path: &Path,
    previous: &Library,
    next: &Library,
    id: MachineId,
    create: impl FnOnce(&Path, u64) -> Result<(), Error>,
) -> Result<(), Error> {
    let disk = next
        .machines
        .iter()
        .find(|m| m.id == id)
        .and_then(|m| m.disk.clone())
        .ok_or_else(|| disk_error("Missing disk allocation definition"))?;
    if !supported(&disk) {
        return Err(disk_error("Hyper-V disks require 64-bit x86 with BIOS or UEFI, or 32-bit x86 with BIOS"));
    }
    crate::save_prepared(path, previous, next, || {
        let dir = directory(path, id)?;
        match fs::create_dir(dir.parent().expect("machine directory has a parent")) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        directory(path, id)?;
        // Exclusive directory creation: never open or overwrite an existing machine's files.
        fs::create_dir(&dir)?;
        let image = dir.join(IMAGE);
        let result = (|| {
            create(&image, u64::from(disk.gib) * GIB)?;
            image_file(&image)?;
            let mut spec = OpenOptions::new().create_new(true).write(true).open(dir.join(SPEC))?;
            spec.write_all(&serde_json::to_vec(&Spec { version: 1, machine: id, disk })?)?;
            spec.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            // Only paths inside the directory this call created; never remove unrelated files.
            let _ = fs::remove_file(dir.join(SPEC));
            let _ = fs::remove_file(image);
            let _ = fs::remove_dir(dir);
        }
        result
    })
}

fn image_file(image: &Path) -> Result<(), Error> {
    let mut signature = [0; 8];
    owned_file(image)?.read_exact(&mut signature)?;
    if &signature != SIGNATURE {
        return Err(disk_error("The BoxCraft disk is not a VHDX image"));
    }
    Ok(())
}

fn lock(path: &Path, id: MachineId) -> Result<Option<File>, Error> {
    let file = owned_file(&directory(path, id)?.join(SPEC))?;
    match file.try_lock().map_err(std::io::Error::from) {
        Ok(()) => Ok(Some(file)),
        Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// A running guest keeps the identity file locked, in this process or another.
pub fn disk_busy(path: &Path, id: MachineId) -> Result<bool, Error> {
    Ok(lock(path, id)?.is_none())
}

pub fn lease(path: &Path, machine: &Machine) -> Result<DiskLease, Error> {
    let dir = directory(path, machine.id)?;
    let image = dir.join(IMAGE);
    let hyperv_lock = lock(path, machine.id)?.ok_or_else(|| disk_error("This disk is already in use"))?;
    // Windows byte locks are mandatory, so read through the handle that holds the lock.
    let mut bytes = Vec::new();
    (&hyperv_lock).take(4097).read_to_end(&mut bytes)?;
    if bytes.len() > 4096 {
        return Err(disk_error("Oversized disk metadata"));
    }
    let spec: Spec = serde_json::from_slice(&bytes)?;
    if spec.version != 1
        || spec.machine != machine.id
        || machine.disk.as_ref().is_some_and(|disk| disk != &spec.disk)
        || !supported(&spec.disk)
    {
        return Err(disk_error("Hyper-V disk identity does not match the library"));
    }
    let mut expected = machine.clone();
    expected.disk = Some(spec.disk.clone());
    expected.validate_disk()?;
    // The capacity inside the image is checked by Hyper-V before every boot.
    image_file(&image)?;
    Ok(DiskLease { dir, image, efi: None, disk: spec.disk, hyperv_lock, snapshots: Vec::new() })
}

impl DiskLease {
    pub fn registered(&self) -> Result<(), Error> {
        Ok(())
    }

    /// Duplicate the locked handle so the exclusive lease can outlive this value: the
    /// desktop session keeps it, and a detached Hyper-V console inherits it.
    pub fn hyperv_lock(&self) -> Result<File, Error> {
        Ok(self.hyperv_lock.try_clone()?)
    }
}

fn unsupported<T>() -> Result<T, Error> {
    Err(disk_error("Cloning, importing and snapshots are not available for Hyper-V disks"))
}

pub fn copy_disk(_: &Path, _: &Library, _: &Library, _: MachineId, _: &DiskLease) -> Result<(), Error> {
    unsupported()
}

pub fn open_virtualbox(_: &Path) -> Result<(RawAppliance, super::VirtualBoxMetadata), Error> {
    Err(Error::Disk("VirtualBox machine import currently requires a Linux x86-64 host".into()))
}

pub fn open_standalone_disk(_: &Path) -> Result<RawAppliance, Error> {
    Err(Error::Disk("Standalone disk import currently requires a Linux x86-64 host".into()))
}

pub fn open_raw_appliance(_: &Path) -> Result<RawAppliance, Error> {
    unsupported()
}

pub fn import_disk(_: &Path, _: &Library, _: &Library, _: MachineId, _: RawAppliance) -> Result<(), Error> {
    unsupported()
}

pub fn pending_clone(_: &Path, _: MachineId) -> Result<(Machine, DiskLease), Error> {
    unsupported()
}

pub(super) fn snapshot(_: &DiskLease, name: &str, _: SnapshotAction) -> Result<(), Error> {
    super::validate_name(name)?;
    unsupported()
}

pub(super) fn rename_snapshot(_: &DiskLease, _: &str, to: &str) -> Result<(), Error> {
    super::validate_name(to)?;
    unsupported()
}

#[cfg(test)]
mod tests {
    use super::*;
    use boxcraft_model::Definition;

    fn fake(image: &Path, _: u64) -> Result<(), Error> {
        Ok(fs::write(image, SIGNATURE)?)
    }

    #[test]
    fn allocation_is_exclusive_recoverable_and_bound_to_the_original_machine() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("library.json");
        let id = MachineId::new_v4();
        let disk =
            Disk { id: MachineId::new_v4(), gib: 4, architecture: Architecture::X86_64, firmware: Firmware::Uefi };
        let cfg = Definition {
            name: "isolated fixture".into(),
            disk_gib: disk.gib,
            architecture: disk.architecture,
            firmware: disk.firmware,
            ..Definition::default()
        };
        let machine = Machine { id, config: cfg, disk: Some(disk.clone()), forwards: vec![], shares: vec![] };
        let before = Library::default();
        let after = Library { machines: vec![machine.clone()] };
        let dir = directory(&path, id).unwrap();

        // A failed image leaves nothing behind and no inventory entry.
        assert!(allocate_with(&path, &before, &after, id, |_, _| Err(disk_error("no Hyper-V"))).is_err());
        assert!(allocate_with(&path, &before, &after, id, |image, _| Ok(fs::write(image, b"not a disk")?)).is_err());
        assert!(!dir.exists());
        assert_eq!(crate::load(&path).unwrap(), before);

        let mut size = 0;
        allocate_with(&path, &before, &after, id, |image, bytes| {
            size = bytes;
            fake(image, bytes)
        })
        .unwrap();
        assert_eq!(size, 4 * GIB);
        assert_eq!(crate::load(&path).unwrap(), after);

        // One holder at a time, including a duplicate that outlives the lease.
        assert!(!disk_busy(&path, id).unwrap());
        let locked = lease(&path, &machine).unwrap();
        assert!(disk_busy(&path, id).unwrap());
        assert!(lease(&path, &machine).unwrap_err().to_string().contains("already in use"));
        let duplicate = locked.hyperv_lock().unwrap();
        drop(locked);
        assert!(lease(&path, &machine).is_err());
        drop(duplicate);

        // An existing directory is never replaced, and its image stays as it was.
        assert!(allocate_with(&path, &after, &after, id, |image, _| Ok(fs::write(image, b"replaced")?)).is_err());
        assert_eq!(fs::read(dir.join(IMAGE)).unwrap(), SIGNATURE);

        // Recovery after a lost inventory commit reads the profile back from the directory.
        let mut diskless = machine.clone();
        diskless.disk = None;
        assert_eq!(lease(&path, &diskless).unwrap().disk, disk);

        let mut different = machine.clone();
        different.disk.as_mut().unwrap().id = MachineId::new_v4();
        assert!(lease(&path, &different).unwrap_err().to_string().contains("identity"));
        different.id = MachineId::new_v4();
        assert!(lease(&path, &different).is_err());
        fs::write(dir.join(IMAGE), b"not a disk").unwrap();
        assert!(lease(&path, &machine).unwrap_err().to_string().contains("VHDX"));
    }

    #[test]
    fn only_x86_profiles_hyper_v_can_boot_are_allocated() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("library.json");
        let id = MachineId::new_v4();
        let disk =
            Disk { id: MachineId::new_v4(), gib: 4, architecture: Architecture::Aarch64, firmware: Firmware::Uefi };
        let cfg =
            Definition { disk_gib: 4, architecture: disk.architecture, firmware: disk.firmware, ..Default::default() };
        let after =
            Library { machines: vec![Machine { id, config: cfg, disk: Some(disk), forwards: vec![], shares: vec![] }] };
        assert!(allocate_with(&path, &Library::default(), &after, id, fake).unwrap_err().to_string().contains("x86"));
        assert!(!directory(&path, id).unwrap().exists());
    }
}
