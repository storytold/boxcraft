//! Automatic snapshots: one before each start from disk, while the disk is still offline.
//! Nothing runs while the guest does, so there are no timed snapshots.
use super::{Definition, Firmware, MachineId, Manager};

const RESERVED: &str = "Names like “Auto 2026-01-31 12.00.00” are reserved for automatic snapshots.";

/// A snapshot the user names must never look automatic, or pruning would delete it.
pub(crate) fn user_name(name: &str) -> Result<(), String> {
    if super::is_automatic_snapshot(name) { Err(RESERVED.into()) } else { Ok(()) }
}

impl Manager {
    /// Keep the newest `keep` automatic snapshots of a powered-off machine. 0 turns them off.
    pub fn set_auto_snapshots(&mut self, id: MachineId, keep: u8) -> Result<(), String> {
        let machine = self.get(id).map_err(|e| e.to_string())?;
        if keep > 0 {
            // Hyper-V snapshots are full disk copies and were never tested with this policy. Apple disks have no snapshots.
            self.qemu_disk_feature(id, "Automatic snapshots are")?;
            if machine.disk.as_ref().is_none_or(|d| d.firmware != Firmware::Bios) {
                return Err("Automatic snapshots need an attached BIOS disk.".into());
            }
            if !machine.data_disks.is_empty() {
                return Err("Automatic snapshots are unavailable for a machine with data disks. A snapshot holds the system disk only.".into());
            }
        }
        let config = Definition { auto_snapshots: keep, ..machine.config.clone() };
        config.validate().map_err(|e| e.to_string())?;
        self.update(id, config).map_err(|e| e.to_string())
    }

    /// Never fails the start: the outcome, including a skip for low space, goes to the troubleshooting log.
    #[cfg(qemu_host)]
    pub(crate) fn auto_snapshot(&self, id: MachineId) {
        use boxcraft_host::managed::log;
        let keep = self.get(id).map_or(0, |m| m.config.auto_snapshots);
        let Ok(dir) = self.disk_dir(id) else { return };
        if keep == 0 {
            return;
        }
        let name = format!("Auto {}", log::stamp().trim_end_matches('Z').replace(':', "."));
        let taken = if self.get(id).is_ok_and(|m| !m.data_disks.is_empty()) {
            Err("Snapshots do not cover this machine's data disks.".into())
        } else {
            self.without_tpm(id, "Snapshots")
                .and_then(|()| self.without_encryption(id, "A snapshot"))
                .and_then(|()| self.lease(id))
                .and_then(|lease| lease.auto_snapshot(&name, keep.into()).map_err(|e| e.to_string()))
        };
        let event = match taken {
            Ok(pruned) if pruned.is_empty() => format!("Automatic snapshot {name} taken."),
            Ok(pruned) => format!("Automatic snapshot {name} taken. Pruned {}.", pruned.join(", ")),
            Err(error) => format!("Automatic snapshot skipped. {error}"),
        };
        log::record(&dir, &[], &event);
    }
}

#[cfg(test)]
mod tests {
    use crate::{Definition, Manager};

    #[test]
    fn policy_is_off_by_default_needs_a_bios_disk_and_reserves_its_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.json");
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), ..Default::default() }).unwrap();
        let untouched = std::fs::read_to_string(&path).unwrap();
        assert!(!untouched.contains("auto_snapshots"));
        // No disk yet, on any host. Where QEMU runs the disk, Linux x86-64 and an Apple silicon Mac, that is the reason.
        let refused = manager.set_auto_snapshots(id, 3).unwrap_err();
        // Where this host's QEMU would run the disk: a Mac without QEMU makes an Apple disk instead.
        let qemu = cfg!(any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64")
        )) && manager.runs_on_qemu(id);
        assert_eq!(refused.contains("BIOS disk"), qemu, "{refused}");
        manager.set_auto_snapshots(id, 0).unwrap();
        assert_eq!(manager.get(id).unwrap().config.auto_snapshots, 0);
        assert!(super::user_name("Auto 2026-12-20 08.31.55").is_err());
        super::user_name("Auto backup").unwrap();
    }
}
