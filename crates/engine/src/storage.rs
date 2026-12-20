//! Explicit permanent allocation. Live ISO sessions never call this module.
use super::{Disk, DiskLease, Error, MachineId, Manager, SnapshotAction, compatibility};
use boxcraft_io::storage;
use std::path::{Path, PathBuf};

/// The definition was removed. Disk bytes are either in the library's Trash
/// or still at their original path if the final filesystem move failed.
#[derive(Debug, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DiskRemoval {
    MovedToTrash { path: PathBuf },
    Kept { path: PathBuf, reason: String },
}

impl Manager {
    pub fn disk_dir(&self, id: MachineId) -> Result<PathBuf, String> {
        self.get(id).map_err(|e| e.to_string())?;
        storage::directory(&self.path, id).map_err(|e| e.to_string())
    }

    /// Where a managed disk lives and the host space its files occupy. Reads metadata only.
    pub fn disk_usage(&self, id: MachineId) -> Result<(PathBuf, u64), String> {
        if self.get(id).map_err(|e| e.to_string())?.disk.is_none() {
            return Err("No disk attached".into());
        }
        let dir = self.disk_dir(id)?;
        let allocated = |meta: std::fs::Metadata| {
            #[cfg(unix)]
            return std::os::unix::fs::MetadataExt::blocks(&meta) * 512;
            #[cfg(not(unix))]
            meta.len()
        };
        // DirEntry metadata does not follow links, so a stray link adds nothing.
        let bytes = std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .filter_map(|entry| entry.ok()?.metadata().ok())
            .filter(std::fs::Metadata::is_file)
            .map(allocated)
            .sum();
        Ok((dir, bytes))
    }

    /// Copy the current disk contents. Snapshots, runtime identity and TPM state stay with the
    /// source: a clone that keeps the TPM setting gets a new, empty TPM at its first start.
    pub fn clone_machine(&mut self, id: MachineId, name: String) -> Result<MachineId, String> {
        let source = self.lease(id)?;
        let mut machine = self.get(id).map_err(|e| e.to_string())?.clone();
        let new_id = MachineId::new_v4();
        machine.id = new_id;
        machine.config.name = name;
        // A clone has its own network identity and must not inherit host listeners.
        machine.forwards.clear();
        // Host folder access is granted per machine, never copied.
        machine.shares.clear();
        machine.disk = Some(Disk { id: MachineId::new_v4(), ..source.disk.clone() });
        let mut next = self.library.clone();
        next.machines.push(machine);
        storage::copy_disk(&self.path, &self.library, &next, new_id, &source).map_err(|e| e.to_string())?;
        self.library = next;
        Ok(new_id)
    }

    /// Install a private copy of a trusted supported appliance; never power it on.
    pub fn import_appliance(
        &mut self,
        path: &Path,
        name: Option<String>,
        architecture: super::Architecture,
        firmware: super::Firmware,
    ) -> Result<MachineId, String> {
        let raw = storage::open_raw_appliance(path).map_err(|err| err.to_string())?;
        self.register_import(raw, name, architecture, firmware, None)
    }

    /// Copy a standalone VDI or VHD into a new powered-off managed machine.
    pub fn import_standalone_disk(
        &mut self,
        path: &Path,
        name: Option<String>,
        architecture: super::Architecture,
        firmware: super::Firmware,
    ) -> Result<MachineId, String> {
        let raw = storage::open_standalone_disk(path).map_err(|err| err.to_string())?;
        self.register_import(raw, name, architecture, firmware, None)
    }

    /// Copy the validated disk and settings of a trusted powered-off VirtualBox machine.
    pub fn import_virtualbox(
        &mut self,
        path: &Path,
        name: Option<String>,
        architecture: super::Architecture,
    ) -> Result<MachineId, String> {
        let (raw, settings) = storage::open_virtualbox(path).map_err(|err| err.to_string())?;
        self.register_import(
            raw,
            name.or(Some(settings.name)),
            architecture,
            settings.firmware,
            Some((settings.cpus, settings.memory_mib)),
        )
    }

    /// Copy the validated disk and settings of a trusted powered-off VMware machine.
    pub fn import_vmware(
        &mut self,
        path: &Path,
        name: Option<String>,
        architecture: super::Architecture,
    ) -> Result<MachineId, String> {
        let (raw, settings) = storage::open_vmware(path).map_err(|err| err.to_string())?;
        self.register_import(
            raw,
            name.or(Some(settings.name)),
            architecture,
            settings.firmware,
            Some((settings.cpus, settings.memory_mib)),
        )
    }

    fn register_import(
        &mut self,
        raw: storage::RawAppliance,
        name: Option<String>,
        architecture: super::Architecture,
        firmware: super::Firmware,
        resources: Option<(u16, u32)>,
    ) -> Result<MachineId, String> {
        use super::{Architecture, Definition, Firmware, Machine};
        if !matches!(architecture, Architecture::X86 | Architecture::X86_64)
            || !matches!(firmware, Firmware::Bios | Firmware::Uefi)
        {
            return Err("Choose the appliance's x86 or x86_64 architecture and BIOS or UEFI firmware".into());
        }
        let id = MachineId::new_v4();
        let mut config = Definition {
            name: name.unwrap_or_else(|| raw.name.clone()),
            guest: "Imported appliance".to_owned(),
            architecture,
            firmware,
            disk_gib: u32::try_from(raw.bytes.div_ceil(1024 * 1024 * 1024)).map_err(|err| err.to_string())?,
            ..Definition::default()
        };
        if let Some((cpus, memory_mib)) = resources {
            config.cpus = cpus;
            config.memory_mib = memory_mib;
        }
        compatibility(&config)?;
        let disk = Disk { id: MachineId::new_v4(), gib: config.disk_gib, architecture, firmware };
        let mut next = self.library.clone();
        next.machines.push(Machine { id, config, disk: Some(disk), forwards: Vec::new(), shares: Vec::new() });
        storage::import_disk(&self.path, &self.library, &next, id, raw).map_err(|err| err.to_string())?;
        self.library = next;
        Ok(id)
    }

    /// Remove a stopped definition and move its own managed disk directory to
    /// the library's Trash. External media are not part of that directory.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub fn remove_with_disk(&mut self, id: MachineId) -> Result<DiskRemoval, String> {
        let lease = self.lease(id)?;
        if self.machine_state(id)? != "off" {
            return Err("Shut down the machine before moving its disk to Trash".into());
        }
        lease.trash_destination().map_err(|e| e.to_string())?;
        self.end_live(id);
        let mut next = self.library.clone();
        next.machines.retain(|m| m.id != id);
        // Publish the removal first. A stale library or failed save cannot
        // move a disk out from under a still-registered VM.
        self.commit(next).map_err(|e| e.to_string())?;
        let path = lease.dir.clone();
        match lease.move_to_trash() {
            Ok(path) => Ok(DiskRemoval::MovedToTrash { path }),
            Err(err) => Ok(DiskRemoval::Kept { path, reason: err.to_string() }),
        }
    }

    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    pub fn remove_with_disk(&mut self, _: MachineId) -> Result<DiskRemoval, String> {
        Err("Moving managed disks to BoxCraft Trash requires Linux x86-64".into())
    }

    /// Grow a powered-off managed disk; it never shrinks. Snapshots must be
    /// deleted first. The guest extends its own partitions and filesystems.
    pub fn resize_disk(&mut self, id: MachineId, gib: u32) -> Result<Disk, String> {
        let mut next = self.library.clone();
        let machine = next.machines.iter_mut().find(|m| m.id == id).ok_or_else(|| Error::Missing(id).to_string())?;
        let Some(disk) = &mut machine.disk else { return Err("No disk is attached".into()) };
        if gib <= disk.gib {
            return Err(format!("This disk already has {} GiB. A disk can grow but never shrink.", disk.gib));
        }
        disk.gib = gib;
        machine.config.disk_gib = gib;
        let disk = disk.clone();
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            if self.machine_state(id)? != "off" {
                return Err("Shut down the machine before resizing its disk".into());
            }
            storage::grow(&self.path, &self.library, &next, id).map_err(|e| e.to_string())?;
            self.library = next;
            Ok(disk)
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        Err(format!("Resizing a managed disk to {} GiB requires Linux x86-64", disk.gib))
    }

    pub fn allocate_disk(&mut self, id: MachineId) -> Result<Disk, String> {
        self.attach_disk(id, false)
    }

    /// Complete a pending commit, never used as a fallback during installation.
    pub fn recover_disk(&mut self, id: MachineId) -> Result<Disk, String> {
        if self.get(id).is_err() {
            // A clone publishes both its disk and a pending definition before
            // the inventory commit. A forgotten machine has no such record.
            let (machine, pending) = storage::pending_clone(&self.path, id)
                .map_err(|e| format!("No recoverable import or clone for {id}. {e}"))?;
            let mut next = self.library.clone();
            next.machines.push(machine);
            self.commit(next).map_err(|e| e.to_string())?;
            let _ = pending.registered();
            return Ok(pending.disk);
        }
        self.attach_disk(id, true)
    }

    fn attach_disk(&mut self, id: MachineId, recover: bool) -> Result<Disk, String> {
        let mut next = self.library.clone();
        let machine = next.machines.iter_mut().find(|m| m.id == id).ok_or_else(|| Error::Missing(id).to_string())?;
        if machine.disk.is_some() {
            return Err("This machine already has a disk".into());
        }
        let cfg = &mut machine.config;
        cfg.firmware = compatibility(cfg)?;
        cfg.architecture = cfg.architecture.resolved();
        let planned =
            Disk { id: MachineId::new_v4(), gib: cfg.disk_gib, firmware: cfg.firmware, architecture: cfg.architecture };
        let pending = recover.then(|| storage::lease(&self.path, machine)).transpose().map_err(|e| e.to_string())?;
        let disk = pending.as_ref().map_or(planned, |p| p.disk.clone());
        machine.disk = Some(disk.clone());
        if recover {
            self.commit(next).map_err(|e| e.to_string())?;
        } else {
            storage::allocate(&self.path, &self.library, &next, id).map_err(|e| e.to_string())?;
            self.library = next;
        }
        Ok(disk)
    }

    pub fn lease(&self, id: MachineId) -> Result<DiskLease, String> {
        let machine = self.get(id).map_err(|e| e.to_string())?;
        if machine.disk.is_none() {
            return Err("No disk is attached".into());
        }
        let lease = storage::lease(&self.path, machine).map_err(|e| e.to_string())?;
        if boxcraft_io::load(&self.path).map_err(|e| e.to_string())? != self.library {
            return Err(boxcraft_io::Error::Conflict.to_string());
        }
        Ok(lease)
    }

    pub(super) fn edit_guard(&self, id: MachineId) -> Result<Option<DiskLease>, Error> {
        if self.get(id)?.disk.is_none() {
            // A live guest started by the CLI holds no disk lease to protect its definition.
            if self.is_running(id) {
                return Err(Error::ManagedDisk("This machine is running. Power it off first.".into()));
            }
            return Ok(None);
        }
        let lease = self.lease(id).map_err(Error::ManagedDisk)?;
        lease.registered()?;
        Ok(Some(lease))
    }

    /// TPM state lives beside the disk and is neither rolled back by a snapshot nor written to
    /// an export. Refuse those while the TPM is on instead of leaving its state out unnoticed.
    pub(super) fn without_tpm(&self, id: MachineId, what: &str) -> Result<(), String> {
        if self.get(id).map_err(|e| e.to_string())?.config.tpm {
            return Err(format!(
                "{what} cannot include this machine's TPM state. Turn the TPM off in Settings first. Its state stays in the machine folder."
            ));
        }
        Ok(())
    }

    /// A running Linux BIOS guest answers over QMP. Otherwise the disk must be free.
    pub fn snapshots(&self, id: MachineId) -> Result<Vec<String>, String> {
        self.without_tpm(id, "Snapshots")?;
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        if self.is_running(id) {
            return Ok(self.live_snapshots(id)?.into_iter().map(|(name, _)| name).collect());
        }
        self.lease(id)?.snapshots().map_err(|e| e.to_string())
    }

    /// On a running Linux BIOS guest, create and restore include memory and device state.
    pub fn snapshot(&self, id: MachineId, name: &str, action: SnapshotAction) -> Result<(), String> {
        self.without_tpm(id, "Snapshots")?;
        if action == SnapshotAction::Create {
            super::autosnap::user_name(name)?;
        }
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        if self.is_running(id) {
            return self.live_snapshot(id, name, action);
        }
        self.lease(id)?.snapshot(name, action).map_err(|e| e.to_string())
    }

    pub fn rename_snapshot(&self, id: MachineId, from: &str, to: &str) -> Result<(), String> {
        self.without_tpm(id, "Snapshots")?;
        if self.is_running(id) {
            return Err("Power off the guest to rename a snapshot.".into());
        }
        super::autosnap::user_name(to)?;
        self.lease(id)?.rename_snapshot(from, to).map_err(|e| e.to_string())
    }
}
