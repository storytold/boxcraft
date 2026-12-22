//! Explicit permanent allocation. Live ISO sessions never call this module.
use super::{DataDisk, Disk, DiskLease, Error, MachineId, Manager, SnapshotAction, compatibility};
use boxcraft_io::{media, storage};
use std::path::{Path, PathBuf};

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
const ENCRYPTION_HOST: &str = "Disk encryption requires a Linux x86-64 host";
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) const SNAPSHOT_OFFLINE: &str =
    "Power off this guest to list or change its snapshots. Only a Linux host snapshots a running guest.";

const GIB: u64 = 1 << 30;

/// Why a disk of `gib`, whose files already hold `held` bytes of the host, cannot fill up within `free` bytes.
/// A sparse disk takes host space only as the guest writes, so this compares what it may still take.
fn shortfall(gib: u32, held: u64, free: u64) -> Option<String> {
    let free_gib = match free / GIB {
        0 => "less than 1 GiB".to_owned(),
        whole => format!("{whole} GiB"),
    };
    ((u64::from(gib) * GIB).saturating_sub(held) > free).then(|| {
        format!(
            "A {gib} GiB disk does not fit: the library's volume has {free_gib} free. Choose a smaller size or free up space."
        )
    })
}

/// Which engine a new disk is asked to use. Once the disk exists its engine never changes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EngineChoice {
    /// QEMU wherever it can run the machine, else the host's own engine.
    #[default]
    Automatic,
    Qemu,
    /// Apple's Virtualization.framework on a Mac, Hyper-V on Windows. Linux has none.
    Native,
}

impl std::str::FromStr for EngineChoice {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        match text {
            "auto" => Ok(Self::Automatic),
            "qemu" => Ok(Self::Qemu),
            "native" => Ok(Self::Native),
            _ => Err("Expected auto, qemu or native".into()),
        }
    }
}

/// One engine this host has for a new disk, and the firmware the disk would get or why this engine
/// cannot run the machine here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EngineOffer {
    pub engine: storage::Engine,
    pub firmware: Result<super::Firmware, String>,
}

/// The engines of this host for a new disk of this machine, QEMU first. [`EngineChoice::Automatic`]
/// takes the first that can run it. Each answer comes from the probe that creating the disk uses:
/// the programs and firmware found now, never the operating system alone.
pub fn disk_engines(cfg: &super::Definition) -> Vec<EngineOffer> {
    let mut offers = Vec::new();
    #[cfg(qemu_host)]
    offers.push(EngineOffer {
        engine: storage::Engine::Qemu,
        firmware: match hyperv_desktop() {
            true => Err(HYPERV_DESKTOP_REASON.into()),
            false => boxcraft_host::qemu_disk(cfg),
        },
    });
    let native = if cfg!(target_os = "macos") {
        Some(storage::Engine::Apple)
    } else if cfg!(target_os = "windows") {
        Some(storage::Engine::HyperV)
    } else {
        None
    };
    offers.extend(native.map(|engine| EngineOffer { engine, firmware: compatibility(cfg) }));
    // Only Apple's framework runs macOS, and only on a Mac with Apple silicon.
    if crate::is_macos(cfg) {
        for offer in &mut offers {
            if offer.engine != storage::Engine::Apple {
                offer.firmware =
                    Err(format!("{} does not run macOS guests. {}", offer.engine.label(), crate::MACOS_HOST));
            } else if !cfg!(target_arch = "aarch64") {
                offer.firmware = Err(crate::MACOS_HOST.into());
            }
        }
    }
    offers
}

/// The firmware of a new disk and whether QEMU runs it, for what was asked and what the host offers.
fn choose(choice: EngineChoice, offers: &[EngineOffer]) -> Result<(super::Firmware, bool), String> {
    let qemu = offers.iter().find(|offer| offer.engine == storage::Engine::Qemu);
    let native = offers.iter().find(|offer| offer.engine != storage::Engine::Qemu);
    let taken =
        |offer: &EngineOffer| offer.firmware.clone().map(|firmware| (firmware, offer.engine == storage::Engine::Qemu));
    match choice {
        EngineChoice::Qemu => match qemu {
            Some(offer) => taken(offer).map_err(|why| format!("QEMU cannot run this machine from a disk here. {why}")),
            None => Err("QEMU does not run disks on this host.".into()),
        },
        EngineChoice::Native => match native {
            Some(offer) => {
                taken(offer).map_err(|why| format!("{} cannot run this machine here. {why}", offer.engine.label()))
            }
            None => Err("This host has no engine of its own for a disk. QEMU runs every disk here.".into()),
        },
        EngineChoice::Automatic => match (qemu.map(taken), native.map(taken)) {
            (Some(Ok(found)), _) | (None | Some(Err(_)), Some(Ok(found))) => Ok(found),
            (Some(Err(reason)), None) => Err(reason),
            (Some(Err(reason)), Some(Err(native))) => Err(format!("{native}. QEMU: {reason}")),
            (None, Some(Err(native))) => Err(format!("{native}. QEMU: QEMU does not run disks on this host.")),
            (None, None) => Err("No engine runs a disk on this host.".into()),
        },
    }
}

/// The firmware of a new disk and whether QEMU runs it. QEMU comes first wherever it can run the
/// machine. On a Mac and on Windows the host's own engine takes the machines QEMU cannot, or every
/// machine when it is asked for by name.
pub(crate) fn new_disk(cfg: &super::Definition, choice: EngineChoice) -> Result<(super::Firmware, bool), String> {
    choose(choice, &disk_engines(cfg))
}

// shortcut: the desktop on Windows cannot yet show, reconnect to or control a QEMU disk guest, which
// there lives only as long as the program that started it. So that desktop keeps creating Hyper-V
// disks and refuses imports, which always make a QEMU disk. Remove this with that desktop work.
static HYPERV_DESKTOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(qemu_host)]
const HYPERV_DESKTOP_REASON: &str =
    "The desktop does not manage QEMU disks on this host yet. Use boxcraft-cli for a QEMU disk or an import.";

/// Keep this process creating Hyper-V disks on Windows, where it otherwise would create QEMU's.
/// Every other host ignores it: there the desktop manages QEMU disks.
pub fn keep_hyperv_disks() {
    HYPERV_DESKTOP.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(qemu_host)]
fn hyperv_desktop() -> bool {
    cfg!(target_os = "windows") && HYPERV_DESKTOP.load(std::sync::atomic::Ordering::Relaxed)
}

/// What a user confirms before a machine with a disk changes its Secure Boot setting.
pub const SECURE_BOOT_CHANGE: &str = "Changing Secure Boot gives this machine a new UEFI variables file, because the one it has was made for the other firmware build. The boot entries, boot order and keys saved in it are lost. A guest that starts through the fallback loader on its disk still boots. The old file stays in the machine folder until the next successful start and comes back if you change the setting back before then.";
/// An import makes a QCOW2 disk, so QEMU must be able to run this machine from a disk here with the
/// firmware the source was set up for.
pub(super) fn qemu_import(config: &super::Definition) -> Result<(), String> {
    #[cfg(qemu_host)]
    {
        if hyperv_desktop() {
            return Err(HYPERV_DESKTOP_REASON.into());
        }
        let firmware = boxcraft_host::qemu_disk(config)?;
        if firmware != config.firmware {
            return Err(format!("QEMU would start this machine with {} firmware here", firmware.label()));
        }
        Ok(())
    }
    #[cfg(not(qemu_host))]
    Err(format!("Importing {} needs QEMU on Linux x86-64, an Apple silicon Mac or Windows x64", config.name))
}

/// Why an import cannot take a name a machine already has, with a free one to use instead.
pub fn name_taken(name: &str, free: &str) -> String {
    format!("A machine named \"{name}\" already exists. Choose another name, such as \"{free}\".")
}

/// The disk profiles an import can make: the ones a managed disk can have. Whether this host can
/// run one is [`qemu_import`]'s question.
pub(super) fn import_profile(architecture: super::Architecture, firmware: super::Firmware) -> Result<(), String> {
    use super::{Architecture, Firmware};
    match (architecture, firmware) {
        (Architecture::X86, Firmware::Bios)
        | (Architecture::X86_64, Firmware::Bios | Firmware::Uefi)
        | (Architecture::Aarch64, Firmware::Uefi) => Ok(()),
        (Architecture::Aarch64, _) => {
            Err("An Arm64 machine starts with UEFI firmware. Choose UEFI (--firmware uefi).".into())
        }
        (Architecture::X86, Firmware::Uefi) => {
            Err("A 32-bit x86 machine starts with BIOS here. Choose BIOS, or x86_64 for a 64-bit system.".into())
        }
        (Architecture::Native, _) => {
            Err("Choose the architecture the disk was installed for: x86, x86_64 or aarch64.".into())
        }
        (_, Firmware::Auto) => Err("Choose the firmware the disk was installed with: bios or uefi.".into()),
    }
}

/// The definition was removed. Disk bytes are either in the library's Trash
/// or still at their original path if the final filesystem move failed.
#[derive(Debug, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DiskRemoval {
    MovedToTrash { path: PathBuf },
    Kept { path: PathBuf, reason: String },
}

/// A machine folder beside the library that no definition points to, with everything in it:
/// the disk, its snapshots, firmware variables and logs. Removing a definition keeps this folder.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct KeptDisk {
    pub id: MachineId,
    pub path: PathBuf,
    /// Host space the files in the folder occupy now, not the disk's capacity.
    pub bytes_on_host: u64,
    /// "QEMU", "Apple Virtualization" or "Hyper-V". None when the folder holds no disk identity.
    pub engine: Option<&'static str>,
}

fn allocated(meta: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::blocks(meta) * 512;
    #[cfg(not(unix))]
    meta.len()
}

/// Host space of the regular files in a machine folder and the folders BoxCraft keeps in it.
/// Reads metadata only and follows no link.
fn folder_bytes(dir: &Path, deeper: u8) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let meta = entry.metadata().ok()?;
            Some(match (meta.is_file(), meta.is_dir() && deeper > 0) {
                (true, _) => allocated(&meta),
                (_, true) => folder_bytes(&entry.path(), deeper - 1),
                _ => 0,
            })
        })
        .sum()
}

impl Manager {
    /// The folder a machine's files are in, if there is one. A definition without a disk has none.
    pub(super) fn kept(&self, id: MachineId) -> Option<KeptDisk> {
        let path = storage::directory(&self.path, id).ok()?;
        std::fs::symlink_metadata(&path).ok().filter(std::fs::Metadata::is_dir)?;
        let engine = storage::engine(&self.path, id).ok().flatten().map(storage::Engine::label);
        Some(KeptDisk { id, bytes_on_host: folder_bytes(&path, 4), path, engine })
    }

    /// Machine folders beside this library that no definition points to, as `remove` leaves them
    /// when it keeps the disk. Read-only: the library is read again and folder metadata is summed.
    pub fn kept_disks(&self) -> Result<Vec<KeptDisk>, String> {
        let library = boxcraft_io::load(&self.path).map_err(|e| e.to_string())?;
        Ok(storage::unlisted(&self.path, &library)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|folder| KeptDisk {
                id: folder.id,
                bytes_on_host: folder_bytes(&folder.path, 4),
                path: folder.path,
                engine: folder.engine.map(storage::Engine::label),
            })
            .collect())
    }

    /// Move one such folder to the library's Trash, whole, and return where it is now. Nothing is
    /// deleted and no space is freed. A folder a definition points to is refused.
    pub fn trash_kept_disk(&self, id: MachineId) -> Result<PathBuf, String> {
        let library = boxcraft_io::load(&self.path).map_err(|e| e.to_string())?;
        let trash = storage::trash_unlisted(&self.path, &library, id).map_err(|e| e.to_string())?;
        // When it went, for the list of Trash. The machine's name left with its definition.
        crate::media_library::note_trashed(&trash, None);
        Ok(trash)
    }

    /// Which engine this machine's disk belongs to: QEMU for a QCOW2 disk, or the host's own for an Apple
    /// raw disk or a Hyper-V VHDX. It is read from the machine folder and never converted. None without a disk.
    pub fn disk_engine(&self, id: MachineId) -> Option<storage::Engine> {
        self.get(id).ok()?.disk.as_ref()?;
        storage::engine(&self.path, id).ok().flatten()
    }

    /// Free bytes on the volume that holds the library and its disks, or `None` where they cannot be read.
    pub fn free_bytes(&self) -> Option<u64> {
        let folder = std::path::absolute(&self.path).ok()?;
        storage::free_bytes(folder.parent()?)
    }

    /// Why a new disk of `gib` cannot be created now: it is larger than the free space of the library's
    /// volume. `None` when it fits or the free space cannot be read. Saving a definition allocates nothing,
    /// so a client shows this as a warning there, and creating or growing a disk refuses with it.
    pub fn disk_space_shortfall(&self, gib: u32) -> Option<String> {
        shortfall(gib, 0, self.free_bytes()?)
    }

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
        // DirEntry metadata does not follow links, so a stray link adds nothing.
        let bytes = std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .filter_map(|entry| entry.ok()?.metadata().ok())
            .filter(std::fs::Metadata::is_file)
            .map(|meta| allocated(&meta))
            .sum();
        Ok((dir, bytes))
    }

    /// The disc kept in this machine's optical drive on this computer. It is host-local state
    /// beside the library, never part of the inventory, and is checked again at each start.
    pub fn optical(&self, id: MachineId) -> Result<Option<PathBuf>, String> {
        self.get(id).map_err(|e| e.to_string())?;
        media::optical(&self.path, id).map_err(|e| e.to_string())
    }

    /// The floppy image kept in this machine's drive A: on this computer. Host-local state like the saved disc.
    pub fn floppy(&self, id: MachineId) -> Result<Option<media::Floppy>, String> {
        self.get(id).map_err(|e| e.to_string())?;
        media::floppy(&self.path, id).map_err(|e| e.to_string())
    }

    /// Save a raw floppy image for drive A:, or clear it with `None`. The guest may write to the file
    /// only when `writable`. A guest that is running with a floppy drive gets the change at once:
    /// the result says whether it did. Only the size of the image is read.
    pub fn set_floppy(&self, id: MachineId, floppy: Option<(&Path, bool)>) -> Result<bool, String> {
        if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            return Err("A floppy drive requires a Linux x86-64 host".into());
        }
        self.get(id).map_err(|e| e.to_string())?;
        // Another client may have added machines since this one loaded the library.
        let current = boxcraft_io::load(&self.path).map_err(|e| e.to_string())?;
        media::set_floppy(&self.path, id, floppy, |known| current.machines.iter().any(|m| m.id == known))
            .map_err(|e| e.to_string())?;
        self.swap_floppy(id, floppy)
    }

    /// Save a regular .iso file for the next starts from disk, or clear it with `None`.
    /// A start from disk inserts the disc and still boots the disk.
    pub fn set_optical(&self, id: MachineId, iso: Option<&Path>) -> Result<(), String> {
        if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            return Err("A saved optical disc requires a Linux x86-64 host".into());
        }
        self.get(id).map_err(|e| e.to_string())?;
        // Another client may have added machines since this one loaded the library.
        let current = boxcraft_io::load(&self.path).map_err(|e| e.to_string())?;
        media::set_optical(&self.path, id, iso, |known| current.machines.iter().any(|m| m.id == known))
            .map_err(|e| e.to_string())
    }

    /// Create an empty data disk beside the system disk of a powered-off machine.
    /// The guest partitions and formats it. Snapshots and clones do not cover data disks.
    pub fn add_data_disk(&mut self, id: MachineId, gib: u32) -> Result<DataDisk, String> {
        let mut next = self.library.clone();
        let machine = next.machines.iter_mut().find(|m| m.id == id).ok_or_else(|| Error::Missing(id).to_string())?;
        if machine.disk.is_none() {
            return Err("Create this machine's system disk before adding a data disk".into());
        }
        self.data_disks(id)?;
        self.without_encryption(id, "A data disk, which would not be encrypted,")?;
        let disk = DataDisk { id: MachineId::new_v4(), gib };
        machine.data_disks.push(disk.clone());
        #[cfg(any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64")
        ))]
        {
            self.not_suspended(id)?;
            if self.machine_state(id)? != "off" {
                return Err("Shut down the machine before adding a disk".into());
            }
            if let Some(reason) = self.disk_space_shortfall(gib) {
                return Err(reason);
            }
            storage::add_data_disk(&self.path, &self.library, &next, id).map_err(|e| e.to_string())?;
            self.library = next;
            Ok(disk)
        }
        // `data_disks` has refused every other host.
        #[cfg(not(any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64")
        )))]
        Err(format!("Adding a {} GiB data disk requires Linux x86-64 or an Apple silicon Mac", disk.gib))
    }

    /// Detach one data disk from a powered-off machine and delete its image for good.
    /// The inventory is committed first, so a failure never leaves a registered disk without its file.
    pub fn remove_data_disk(&mut self, id: MachineId, disk: MachineId) -> Result<(), String> {
        let mut next = self.library.clone();
        let machine = next.machines.iter_mut().find(|m| m.id == id).ok_or_else(|| Error::Missing(id).to_string())?;
        let before = machine.data_disks.len();
        machine.data_disks.retain(|d| d.id != disk);
        if machine.data_disks.len() == before {
            return Err(format!("This machine has no data disk {disk}"));
        }
        self.not_suspended(id)?;
        if self.machine_state(id)? != "off" {
            return Err("Shut down the machine before removing a disk".into());
        }
        let lease = self.lease(id)?;
        let image = storage::data_image(&lease.dir, disk);
        self.commit(next).map_err(|e| e.to_string())?;
        std::fs::remove_file(&image).map_err(|e| {
            format!("The disk was detached, but its file could not be deleted ({e}). It is kept at {}", image.display())
        })
    }

    /// Copy the current disk contents. Snapshots, runtime identity and TPM state stay with the
    /// source: a clone that keeps the TPM setting gets a new, empty TPM at its first start.
    pub fn clone_machine(&mut self, id: MachineId, name: String) -> Result<MachineId, String> {
        if !self.get(id).map_err(|e| e.to_string())?.data_disks.is_empty() {
            return Err("Cloning a machine with data disks is not supported. Clone copies the system disk only.".into());
        }
        self.without_encryption(id, "A clone")?;
        // A running guest holds its image open. Say so here, before a disk tool reports the lock.
        if self.is_running(id) {
            return Err("Shut down the machine before cloning it".into());
        }
        let source = self.lease(id)?;
        let mut machine = self.get(id).map_err(|e| e.to_string())?.clone();
        let new_id = MachineId::new_v4();
        machine.id = new_id;
        machine.config.name = name;
        machine.created = super::now();
        // A clone has its own network identity and must not inherit host listeners.
        machine.forwards.clear();
        machine.config.remote_display = None;
        // Host folder access is granted per machine, never copied.
        machine.shares.clear();
        machine.disk = Some(Disk { id: MachineId::new_v4(), ..source.disk.clone() });
        let mut next = self.library.clone();
        next.machines.push(machine);
        storage::copy_disk(&self.path, &self.library, &next, new_id, &source).map_err(|e| e.to_string())?;
        self.library = next;
        Ok(new_id)
    }

    /// Install a private copy of a trusted supported appliance; never power it on. What the caller
    /// leaves unsaid comes from the descriptor, and an appliance that does not say it either is refused.
    pub fn import_appliance(
        &mut self,
        path: &Path,
        name: Option<String>,
        architecture: Option<super::Architecture>,
        firmware: Option<super::Firmware>,
        guest: Option<String>,
    ) -> Result<MachineId, String> {
        let raw = storage::open_raw_appliance(path).map_err(|err| err.to_string())?;
        let architecture = architecture.or(raw.declared.architecture).ok_or(
            "This appliance does not say its architecture. Choose it with --architecture: x86, x86_64 or aarch64.",
        )?;
        let firmware = firmware
            .or(raw.declared.firmware)
            .ok_or("This appliance does not say its firmware. Choose it with --firmware: bios or uefi.")?;
        // Each comes from the descriptor on its own. One it does not state, or states in a way
        // the reader could not use, keeps the default of a new machine.
        let default = super::Definition::default();
        let resources =
            (raw.declared.cpus.unwrap_or(default.cpus), raw.declared.memory_mib.unwrap_or(default.memory_mib));
        self.register_import(raw, name, architecture, firmware, Some(resources), guest)
    }

    /// Copy a standalone VDI, VHD or VMDK into a new powered-off managed machine. A disk file
    /// records no settings, so `guest` is the only way to say which devices its system expects.
    pub fn import_standalone_disk(
        &mut self,
        path: &Path,
        name: Option<String>,
        architecture: super::Architecture,
        firmware: super::Firmware,
        guest: Option<String>,
    ) -> Result<MachineId, String> {
        let raw = storage::open_standalone_disk(path).map_err(|err| err.to_string())?;
        self.register_import(raw, name, architecture, firmware, None, guest)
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
            None,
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
            None,
        )
    }

    fn register_import(
        &mut self,
        raw: storage::RawAppliance,
        name: Option<String>,
        architecture: super::Architecture,
        firmware: super::Firmware,
        resources: Option<(u16, u32)>,
        guest: Option<String>,
    ) -> Result<MachineId, String> {
        use super::{Definition, Machine};
        import_profile(architecture, firmware)?;
        let id = MachineId::new_v4();
        let name = name.unwrap_or_else(|| raw.name.clone());
        // Refused before the copy, which can take minutes, with the clash named and a free name offered.
        if self.has_name(&name) {
            return Err(name_taken(&name, &self.free_name(&name)));
        }
        let mut config = Definition {
            name,
            // The label decides the devices of some machines: Windows on the Arm board gets the
            // disk and disc drive it has drivers for. A choice made here wins over the appliance's.
            guest: guest.or_else(|| raw.declared.guest.clone()).unwrap_or_else(|| "Imported appliance".to_owned()),
            architecture,
            firmware,
            disk_gib: u32::try_from(raw.bytes.div_ceil(1024 * 1024 * 1024)).map_err(|err| err.to_string())?,
            // An imported machine is someone else's system. It stays off the network until its owner connects it.
            network: boxcraft_model::Network::Disconnected,
            ..Definition::default()
        };
        if let Some((cpus, memory_mib)) = resources {
            config.cpus = cpus;
            config.memory_mib = memory_mib;
        }
        config.validate().map_err(|e| e.to_string())?;
        qemu_import(&config)?;
        let disk = Disk { id: MachineId::new_v4(), gib: config.disk_gib, architecture, firmware };
        let mut next = self.library.clone();
        next.machines.push(Machine {
            id,
            config,
            disk: Some(disk),
            forwards: Vec::new(),
            shares: Vec::new(),
            data_disks: Vec::new(),
            created: super::now(),
        });
        storage::import_disk(&self.path, &self.library, &next, id, raw).map_err(|err| err.to_string())?;
        self.library = next;
        Ok(id)
    }

    /// Remove a stopped definition and move its own managed disk directory to
    /// the library's Trash. External media are not part of that directory.
    #[cfg(qemu_host)]
    pub fn remove_with_disk(&mut self, id: MachineId) -> Result<DiskRemoval, String> {
        self.stopped(id, "Shut down the machine before moving its disk to Trash")?;
        let lease = self.lease(id)?;
        lease.trash_destination().map_err(|e| e.to_string())?;
        self.end_live(id);
        let owner = self.get(id).map(|machine| (machine.config.name.clone(), machine.config.guest.clone()));
        let mut next = self.library.clone();
        next.machines.retain(|m| m.id != id);
        // Publish the removal first. A stale library or failed save cannot
        // move a disk out from under a still-registered VM.
        self.commit(next).map_err(|e| e.to_string())?;
        let path = lease.dir.clone();
        match lease.move_to_trash() {
            Ok(path) => {
                // So the list of Trash can say whose disk this was.
                if let Ok((name, guest)) = &owner {
                    crate::media_library::note_trashed(&path, Some((name, guest)));
                }
                Ok(DiskRemoval::MovedToTrash { path })
            }
            Err(err) => Ok(DiskRemoval::Kept { path, reason: err.to_string() }),
        }
    }

    #[cfg(not(qemu_host))]
    pub fn remove_with_disk(&mut self, _: MachineId) -> Result<DiskRemoval, String> {
        Err("Moving managed disks to BoxCraft Trash requires a QEMU disk".into())
    }

    /// Grow a powered-off managed disk; it never shrinks. Snapshots must be
    /// deleted first. The guest extends its own partitions and filesystems.
    pub fn resize_disk(&mut self, id: MachineId, gib: u32) -> Result<Disk, String> {
        let mut next = self.library.clone();
        let machine = next.machines.iter_mut().find(|m| m.id == id).ok_or_else(|| Error::Missing(id).to_string())?;
        let Some(disk) = &mut machine.disk else { return Err("No disk is attached".into()) };
        self.without_encryption(id, "A resize")?;
        if gib <= disk.gib {
            return Err(format!("This disk already has {} GiB. A disk can grow but never shrink.", disk.gib));
        }
        // What the disk already holds is not asked of the volume a second time.
        let held = self.disk_usage(id).map_or(0, |usage| usage.1);
        if let Some(reason) = self.free_bytes().and_then(|free| shortfall(gib, held, free)) {
            return Err(reason);
        }
        disk.gib = gib;
        machine.config.disk_gib = gib;
        let disk = disk.clone();
        #[cfg(qemu_host)]
        {
            self.not_suspended(id)?;
            if self.machine_state(id)? != "off" {
                return Err("Shut down the machine before resizing its disk".into());
            }
            storage::grow(&self.path, &self.library, &next, id).map_err(|e| e.to_string())?;
            self.library = next;
            Ok(disk)
        }
        #[cfg(not(qemu_host))]
        Err(format!("Resizing a managed disk to {} GiB requires a QEMU disk", disk.gib))
    }

    /// Change the Secure Boot setting. A machine with a disk gets the matching firmware build and a new
    /// variables file, which `confirmed` must allow: see [`SECURE_BOOT_CHANGE`].
    pub fn set_secure_boot(
        &mut self,
        id: MachineId,
        mode: boxcraft_model::SecureBoot,
        confirmed: bool,
    ) -> Result<(), String> {
        let mut next = self.library.clone();
        let machine = next.machines.iter_mut().find(|m| m.id == id).ok_or_else(|| Error::Missing(id).to_string())?;
        machine.config.secure_boot = mode;
        machine.config.validate().map_err(|e| e.to_string())?;
        if machine.disk.is_none() {
            let config = machine.config.clone();
            return self.update(id, config).map_err(|e| e.to_string());
        }
        self.not_suspended(id)?;
        if self.machine_state(id)? != "off" {
            return Err("Shut down the machine before changing Secure Boot".into());
        }
        // An interrupted change left the disk ahead of the definition. Finishing it replaces nothing.
        if self.lease(id)?.secure_boot != mode && !confirmed {
            return Err(format!("{SECURE_BOOT_CHANGE} Confirm to continue."));
        }
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            storage::set_secure_boot(&self.path, &self.library, &next, id).map_err(|e| e.to_string())?;
            self.library = next;
            Ok(())
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        Err("Changing Secure Boot on a machine with a disk requires a Linux x86-64 host".into())
    }

    pub fn allocate_disk(&mut self, id: MachineId) -> Result<Disk, String> {
        self.allocate_disk_on(id, EngineChoice::Automatic)
    }

    /// Create the disk for the engine asked for, or refuse with the reason that engine cannot run
    /// this machine here. Nothing is created on a refusal, and no other engine is tried.
    pub fn allocate_disk_on(&mut self, id: MachineId, engine: EngineChoice) -> Result<Disk, String> {
        self.attach_disk(id, false, None, engine)
    }

    /// What [`disk_engines`] says for this machine as it is saved.
    pub fn disk_engines(&self, id: MachineId) -> Result<Vec<EngineOffer>, String> {
        Ok(disk_engines(&self.get(id).map_err(|e| e.to_string())?.config))
    }

    /// Create the new disk LUKS-encrypted. The passphrase is not saved anywhere.
    pub fn allocate_encrypted_disk(&mut self, id: MachineId, passphrase: &str) -> Result<Disk, String> {
        self.attach_disk(id, false, Some(passphrase), EngineChoice::Automatic)
    }

    /// Whether the system disk is encrypted, read from the image header without opening the disk.
    pub fn disk_encrypted(&self, id: MachineId) -> Result<bool, String> {
        if self.get(id).map_err(|e| e.to_string())?.disk.is_none() {
            return Ok(false);
        }
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        return storage::is_encrypted(&self.path, id).map_err(|e| e.to_string());
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        Ok(false)
    }

    /// Encrypt (`new` only), decrypt (`old` only) or change the passphrase of a powered-off
    /// system disk. The inventory does not change, and neither passphrase is saved.
    pub fn set_disk_passphrase(&self, id: MachineId, old: Option<&str>, new: Option<&str>) -> Result<(), String> {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            self.not_suspended(id)?;
            if self.machine_state(id)? != "off" {
                return Err("Shut down the machine before changing its disk encryption".into());
            }
            // The lease check also refuses a library that changed since it was loaded.
            drop(self.lease(id)?);
            storage::recrypt(&self.path, self.get(id).map_err(|e| e.to_string())?, old, new).map_err(|e| e.to_string())
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            let _ = (id, old, new);
            Err(ENCRYPTION_HOST.into())
        }
    }

    /// Only a start and `set_disk_passphrase` take a passphrase. Every other disk operation
    /// would need one too, or would write the contents out unencrypted, so it is refused.
    pub(super) fn without_encryption(&self, id: MachineId, what: &str) -> Result<(), String> {
        if self.disk_encrypted(id) == Ok(true) {
            return Err(format!(
                "{what} is not available while this disk is encrypted. Remove the encryption first, then encrypt the disk again afterwards."
            ));
        }
        Ok(())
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
        self.attach_disk(id, true, None, EngineChoice::Automatic)
    }

    fn attach_disk(
        &mut self,
        id: MachineId,
        recover: bool,
        key: Option<&str>,
        engine: EngineChoice,
    ) -> Result<Disk, String> {
        let mut next = self.library.clone();
        let machine = next.machines.iter_mut().find(|m| m.id == id).ok_or_else(|| Error::Missing(id).to_string())?;
        if machine.disk.is_some() {
            return Err("This machine already has a disk".into());
        }
        let cfg = &mut machine.config;
        // An engine that cannot run the machine is the first reason, as no free space would make it run.
        let (firmware, qemu) = new_disk(cfg, engine)?;
        // A recovery registers a disk that already exists, so only a new one is checked.
        if !recover && let Some(reason) = self.disk_space_shortfall(cfg.disk_gib) {
            return Err(reason);
        }
        debug_assert!(qemu || !cfg!(target_os = "linux"), "Linux has no other engine");
        cfg.firmware = firmware;
        cfg.architecture = cfg.architecture.resolved();
        let planned =
            Disk { id: MachineId::new_v4(), gib: cfg.disk_gib, firmware: cfg.firmware, architecture: cfg.architecture };
        let pending = recover.then(|| storage::lease(&self.path, machine)).transpose().map_err(|e| e.to_string())?;
        let disk = pending.as_ref().map_or(planned, |p| p.disk.clone());
        machine.disk = Some(disk.clone());
        if recover {
            self.commit(next).map_err(|e| e.to_string())?;
        } else {
            match key {
                #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
                Some(key) => storage::allocate_encrypted(&self.path, &self.library, &next, id, key),
                #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
                Some(_) => return Err(ENCRYPTION_HOST.into()),
                #[cfg(any(target_os = "windows", all(target_os = "macos", target_arch = "aarch64")))]
                None if !qemu => storage::allocate_native(&self.path, &self.library, &next, id),
                None => storage::allocate(&self.path, &self.library, &next, id),
            }
            .map_err(|e| e.to_string())?;
            self.library = next;
        }
        Ok(disk)
    }

    pub fn lease(&self, id: MachineId) -> Result<DiskLease, String> {
        let machine = self.get(id).map_err(|e| e.to_string())?;
        if machine.disk.is_none() {
            return Err("No disk is attached".into());
        }
        // Only QEMU on Linux and on a Mac attaches data disks. Never start or edit such a machine without them.
        if !machine.data_disks.is_empty()
            && let Err(why) = self.data_disks(id)
        {
            return Err(format!("This machine has data disks. {why}"));
        }
        #[cfg(all(windows, qemu_host))]
        self.release_stopped();
        let lease = storage::lease(&self.path, machine).map_err(|e| e.to_string())?;
        if boxcraft_io::load(&self.path).map_err(|e| e.to_string())? != self.library {
            return Err(boxcraft_io::Error::Conflict.to_string());
        }
        Ok(lease)
    }

    pub(super) fn edit_guard(&self, id: MachineId) -> Result<Option<DiskLease>, Error> {
        // A live guest started by the CLI holds no disk lease to protect its definition, with or without
        // a disk. Asked before taking the lease, which on some hosts is itself what marks a disk as in use.
        let running = self.is_running(id);
        self.not_suspended(id).map_err(Error::ManagedDisk)?;
        let refused = || Error::ManagedDisk("This machine is running. Power it off first.".into());
        if self.get(id)?.disk.is_none() {
            return if running { Err(refused()) } else { Ok(None) };
        }
        // The running guest holds the image open, so the lease would fail with the disk tool's lock error.
        if running {
            return Err(refused());
        }
        let lease = self.lease(id).map_err(Error::ManagedDisk)?;
        lease.registered()?;
        Ok(Some(lease))
    }

    /// Refuse with `refusal` unless the guest is powered off, before any disk tool opens its image. A
    /// running guest counts even when it gives no status, as while another client holds its command channel.
    #[cfg(qemu_host)]
    pub(super) fn stopped(&self, id: MachineId, refusal: &str) -> Result<(), String> {
        self.not_suspended(id)?;
        if self.is_running(id) || self.machine_state(id)? != "off" {
            return Err(refusal.into());
        }
        Ok(())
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
        self.without_encryption(id, "A snapshot")?;
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        if self.is_running(id) {
            return Ok(self.live_snapshots(id)?.into_iter().map(|(name, _)| name).collect());
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        if self.is_running(id) {
            return Err(SNAPSHOT_OFFLINE.into());
        }
        self.lease(id)?.snapshots().map_err(|e| e.to_string())
    }

    /// On a running Linux BIOS guest, create and restore include memory and device state.
    pub fn snapshot(&self, id: MachineId, name: &str, action: SnapshotAction) -> Result<(), String> {
        self.without_tpm(id, "Snapshots")?;
        self.without_encryption(id, "A snapshot")?;
        if action == SnapshotAction::Create {
            super::autosnap::user_name(name)?;
        }
        self.not_suspended(id)?;
        // A snapshot holds the system disk only. Restoring one would leave the data disks out of step.
        if action != SnapshotAction::Delete && self.get(id).is_ok_and(|m| !m.data_disks.is_empty()) {
            return Err(
                "Snapshots do not cover data disks, so this machine cannot create or restore one. Existing snapshots can be listed, renamed and deleted.".into(),
            );
        }
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        if self.is_running(id) {
            return self.live_snapshot(id, name, action);
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        if self.is_running(id) {
            return Err(SNAPSHOT_OFFLINE.into());
        }
        self.lease(id)?.snapshot(name, action).map_err(|e| e.to_string())
    }

    pub fn rename_snapshot(&self, id: MachineId, from: &str, to: &str) -> Result<(), String> {
        self.without_tpm(id, "Snapshots")?;
        self.without_encryption(id, "A snapshot")?;
        if self.is_running(id) {
            return Err("Power off the guest to rename a snapshot.".into());
        }
        self.not_suspended(id)?;
        super::autosnap::user_name(to)?;
        self.lease(id)?.rename_snapshot(from, to).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::{EngineChoice, EngineOffer, choose};
    use crate::{Definition, DiskEngine, Firmware, Manager};

    #[test]
    fn a_new_disk_takes_qemu_first_falls_back_only_when_not_asked_by_name_and_says_why() {
        let offer =
            |engine, firmware: Result<Firmware, &str>| EngineOffer { engine, firmware: firmware.map_err(String::from) };
        let (qemu, apple) = (offer(DiskEngine::Qemu, Ok(Firmware::Uefi)), offer(DiskEngine::Apple, Ok(Firmware::Uefi)));
        let missing = offer(DiskEngine::Qemu, Err("QEMU was not found"));
        let foreign = offer(DiskEngine::Apple, Err("Apple virtualization requires native-architecture UEFI media"));
        // Both can run it: QEMU unless the host's own engine is named.
        let both = [qemu.clone(), apple.clone()];
        assert_eq!(choose(EngineChoice::Automatic, &both), Ok((Firmware::Uefi, true)));
        assert_eq!(choose(EngineChoice::Qemu, &both), Ok((Firmware::Uefi, true)));
        assert_eq!(choose(EngineChoice::Native, &both), Ok((Firmware::Uefi, false)));
        // QEMU missing: Automatic falls back, and QEMU by name is refused with the probe's reason.
        let fallback = [missing.clone(), apple];
        assert_eq!(choose(EngineChoice::Automatic, &fallback), Ok((Firmware::Uefi, false)));
        assert!(choose(EngineChoice::Qemu, &fallback).unwrap_err().contains("QEMU was not found"));
        // An x86 machine on a Mac: only QEMU, and the host's own engine by name is refused, never swapped.
        let emulated = [offer(DiskEngine::Qemu, Ok(Firmware::Bios)), foreign.clone()];
        assert_eq!(choose(EngineChoice::Automatic, &emulated), Ok((Firmware::Bios, true)));
        let refusal = choose(EngineChoice::Native, &emulated).unwrap_err();
        assert!(refusal.contains("Apple Virtualization") && refusal.contains("native-architecture"), "{refusal}");
        // Neither: both reasons are given.
        let neither = choose(EngineChoice::Automatic, &[missing.clone(), foreign]).unwrap_err();
        assert!(neither.contains("QEMU was not found") && neither.contains("native-architecture"), "{neither}");
        // Linux has one engine.
        assert_eq!(choose(EngineChoice::Automatic, &[missing]), Err("QEMU was not found".into()));
        assert!(choose(EngineChoice::Native, &[qemu]).is_err());
    }

    #[test]
    fn this_host_offers_qemu_first_and_its_own_engine_where_it_has_one() {
        let offers = super::disk_engines(&Definition::default());
        let engines: Vec<_> = offers.iter().map(|offer| offer.engine).collect();
        if cfg!(target_os = "linux") {
            assert!(engines.iter().all(|engine| *engine == DiskEngine::Qemu));
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            assert_eq!(engines, [DiskEngine::Qemu, DiskEngine::Apple]);
        } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(engines, [DiskEngine::Qemu, DiskEngine::HyperV]);
        }
        assert!("native".parse::<EngineChoice>() == Ok(EngineChoice::Native) && "vz".parse::<EngineChoice>().is_err());
    }

    #[test]
    fn a_disk_fits_only_while_what_it_may_still_take_is_within_the_free_space() {
        use super::{GIB, shortfall};
        let free = 10 * GIB;
        assert_eq!(shortfall(10, 0, free), None);
        let refusal = shortfall(11, 0, free).unwrap();
        assert!(refusal.contains("11 GiB") && refusal.contains("10 GiB free"), "{refusal}");
        // A disk that already holds host space asks only for the rest.
        assert_eq!(shortfall(15, 5 * GIB, free), None);
        assert!(shortfall(16, 5 * GIB, free).is_some());
        assert!(shortfall(1, 0, GIB - 1).unwrap().contains("less than 1 GiB free"));
    }

    #[test]
    fn a_data_disk_needs_a_system_disk_and_a_saved_disc_stays_beside_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.json");
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), ..Default::default() }).unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(manager.add_data_disk(id, 1).unwrap_err().contains("system disk"));
        assert!(manager.remove_data_disk(id, id).unwrap_err().contains("no data disk"));
        let iso = dir.path().join("tools.iso");
        std::fs::write(&iso, b"disc").unwrap();
        assert_eq!(manager.optical(id).unwrap(), None);
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            assert!(manager.set_optical(id, Some(&dir.path().join("missing.iso"))).is_err());
            manager.set_optical(id, Some(&iso)).unwrap();
            // A new client finds the disc again.
            assert_eq!(Manager::open(Some(path.clone())).unwrap().optical(id).unwrap(), Some(iso));
            manager.set_optical(id, None).unwrap();
        } else {
            assert!(manager.set_optical(id, Some(&iso)).is_err());
        }
        assert_eq!(manager.optical(id).unwrap(), None);
        assert_eq!(std::fs::read(&path).unwrap(), before, "the portable inventory holds no media path");
    }

    /// The folder stands in for a QEMU disk: its identity file and some image bytes. Nothing opens the image.
    #[cfg(qemu_host)]
    #[test]
    fn a_removed_definition_reports_the_folder_it_keeps_which_is_then_listed_and_can_go_to_trash() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = Manager::open(Some(dir.path().join("lab.json"))).unwrap();
        let named = |name: &str| Definition { name: name.into(), ..Default::default() };
        let (id, plain) = (manager.create(named("Lab")).unwrap(), manager.create(named("Plain")).unwrap());
        let folder = manager.disk_dir(id).unwrap();
        let mut private = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut private, 0o700);
        private.recursive(true).create(&folder).unwrap();
        let spec = format!(
            r#"{{"version":1,"machine":"{id}","disk":{{"id":"{plain}","gib":1,"architecture":"x86_64","firmware":"bios"}},"code":null}}"#
        );
        std::fs::write(folder.join("spec.json"), spec).unwrap();
        std::fs::write(folder.join("disk.qcow2"), vec![7; 1 << 16]).unwrap();

        assert!(manager.kept_disks().unwrap().is_empty(), "a definition points to the only folder");
        assert!(manager.trash_kept_disk(id).is_err(), "and that folder is not moved");
        assert_eq!(manager.remove(plain).unwrap(), None, "no folder, nothing kept");
        let kept = manager.remove(id).unwrap().expect("the kept folder is reported");
        assert_eq!((kept.id, &kept.path, kept.engine), (id, &folder, Some("QEMU")));
        assert!(kept.bytes_on_host >= 1 << 16, "{kept:?}");
        assert!(folder.join("disk.qcow2").is_file());
        assert_eq!(manager.kept_disks().unwrap(), [kept]);

        let trash = manager.trash_kept_disk(id).unwrap();
        assert_eq!(std::fs::read(trash.join("disk.qcow2")).unwrap(), vec![7; 1 << 16]);
        assert!(!folder.exists() && manager.kept_disks().unwrap().is_empty());
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires qemu-img"]
    fn data_disks_are_staged_leased_attached_refused_by_snapshot_and_clone_and_deleted() {
        use crate::{ApplianceExport, DiskRemoval, SnapshotAction};
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mut manager = Manager::open(Some(dir.path().join("lab.json"))).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), disk_gib: 1, ..Default::default() }).unwrap();
        manager.allocate_disk(id).unwrap();
        manager.snapshot(id, "Before", SnapshotAction::Create).unwrap();
        let first = manager.add_data_disk(id, 1).unwrap();
        let second = manager.add_data_disk(id, 2).unwrap();
        let third = manager.add_data_disk(id, 3).unwrap();
        assert!(manager.add_data_disk(id, 1).unwrap_err().contains("free drive slot"));
        let lease = manager.lease(id).unwrap();
        assert_eq!(lease.data.len(), 3);
        for image in &lease.data {
            assert_eq!(image.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        let (folder, moved) = (lease.dir.clone(), lease.data[1].clone());
        drop(lease);
        assert_eq!(
            folder.read_dir().unwrap().count(),
            6,
            "disk, spec, the snapshot record, three data disks and no staging file"
        );
        let argv = manager.qemu_preview(id).unwrap().join(" ");
        assert!(argv.contains("bus=ide.1,unit=0,drive=data0") && argv.contains("bus=ide.5,unit=0,drive=data2"));
        // What does not cover data disks refuses them instead of leaving them behind.
        for error in [
            manager.snapshot(id, "After", SnapshotAction::Create).unwrap_err(),
            manager.snapshot(id, "Before", SnapshotAction::Restore).unwrap_err(),
            manager.clone_machine(id, "Copy".into()).unwrap_err(),
            manager
                .export_appliance(id, &dir.path().join("out.ova"), ApplianceExport::Ova, Default::default())
                .unwrap_err(),
        ] {
            assert!(error.contains("data disks"), "{error}");
        }
        manager.snapshot(id, "Before", SnapshotAction::Delete).unwrap();
        // A missing or resized data disk fails closed for every leased operation, including start.
        let aside = dir.path().join("aside.qcow2");
        std::fs::rename(&moved, &aside).unwrap();
        assert!(manager.lease(id).unwrap_err().contains(&second.id.to_string()));
        assert!(manager.remove_data_disk(id, first.id).is_err());
        std::fs::rename(&aside, &moved).unwrap();
        manager.remove_data_disk(id, first.id).unwrap();
        assert_eq!(manager.get(id).unwrap().data_disks, [second, third.clone()]);
        assert!(!boxcraft_io::storage::data_image(&folder, first.id).exists());
        // The system disk still grows, and Trash takes the remaining data disks with it.
        manager.resize_disk(id, 2).unwrap();
        let DiskRemoval::MovedToTrash { path } = manager.remove_with_disk(id).unwrap() else { panic!("kept") };
        assert!(boxcraft_io::storage::data_image(&path, third.id).is_file());
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn an_encrypted_disk_keeps_its_passphrase_out_of_the_library_and_refuses_what_would_need_it() {
        use crate::{ApplianceExport, SnapshotAction};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.json");
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), disk_gib: 1, ..Default::default() }).unwrap();
        assert!(manager.allocate_encrypted_disk(id, "two\nlines").is_err());
        assert_eq!(manager.disk_encrypted(id), Ok(false));
        manager.allocate_encrypted_disk(id, "only-a-fixture").unwrap();
        assert_eq!(manager.disk_encrypted(id), Ok(true));
        // The image header alone says the disk is encrypted. The library gains no field.
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("fixture") && !saved.contains("crypt"), "{saved}");
        let argv = manager.qemu_preview(id).unwrap().join(" ");
        assert!(argv.contains("secret,id=disk-key,file=/dev/stdin") && !argv.contains("fixture"), "{argv}");
        for error in [
            manager.snapshots(id).map(drop).unwrap_err(),
            manager.snapshot(id, "Before", SnapshotAction::Create).unwrap_err(),
            manager.clone_machine(id, "Copy".into()).map(drop).unwrap_err(),
            manager.resize_disk(id, 2).map(drop).unwrap_err(),
            manager.add_data_disk(id, 1).map(drop).unwrap_err(),
            manager.export_disk(id, &dir.path().join("out.vdi"), Default::default()).map(drop).unwrap_err(),
            manager
                .export_appliance(id, &dir.path().join("out.ova"), ApplianceExport::Ova, Default::default())
                .map(drop)
                .unwrap_err(),
            manager.start(id, None, &Default::default()).map(drop).unwrap_err(),
        ] {
            assert!(error.contains("encrypted"), "{error}");
        }
        // A wrong passphrase changes nothing, and the folder holds no staging file afterwards.
        let folder = manager.disk_dir(id).unwrap();
        let before = std::fs::read(folder.join("disk.qcow2")).unwrap();
        assert!(manager.set_disk_passphrase(id, Some("wrong"), None).unwrap_err().contains("Wrong passphrase"));
        assert!(manager.set_disk_passphrase(id, None, Some("another")).unwrap_err().contains("is encrypted"));
        assert_eq!(std::fs::read(folder.join("disk.qcow2")).unwrap(), before);
        manager.set_disk_passphrase(id, Some("only-a-fixture"), Some("second-fixture")).unwrap();
        assert!(
            manager.set_disk_passphrase(id, Some("only-a-fixture"), None).unwrap_err().contains("Wrong passphrase")
        );
        manager.set_disk_passphrase(id, Some("second-fixture"), None).unwrap();
        assert_eq!(manager.disk_encrypted(id), Ok(false));
        assert_eq!(folder.read_dir().unwrap().count(), 2, "disk and spec, no staging file");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
        // Converting would drop snapshots, so a disk that has one is not encrypted.
        manager.snapshot(id, "Plain", SnapshotAction::Create).unwrap();
        assert!(manager.set_disk_passphrase(id, None, Some("third-fixture")).unwrap_err().contains("snapshots"));
    }
}
