use super::{MachineId, Manager};
pub use boxcraft_io::storage::{ApplianceExport, DiskExport};
use std::path::{Path, PathBuf};

impl Manager {
    /// Export a standalone VirtualBox disk from an explicitly selected VM
    /// without changing its managed storage, inventory or power state.
    #[cfg(qemu_host)]
    pub fn export_disk(&self, id: MachineId, destination: &Path) -> Result<DiskExport, String> {
        self.without_tpm(id, "A disk export")?;
        self.without_encryption(id, "A disk export")?;
        let lease = self.lease(id)?;
        self.not_suspended(id)?;
        if self.machine_state(id)? != "off" {
            return Err("Shut down the machine before exporting its disk".into());
        }
        lease.export_disk(destination).map_err(|err| err.to_string())
    }

    /// Cold-export the current disk view and basic BIOS hardware as an appliance.
    #[cfg(qemu_host)]
    pub fn export_appliance(
        &self,
        id: MachineId,
        destination: &Path,
        mode: ApplianceExport,
    ) -> Result<PathBuf, String> {
        self.without_tpm(id, "An appliance export")?;
        self.without_encryption(id, "An appliance export")?;
        let lease = self.lease(id)?;
        self.not_suspended(id)?;
        if self.machine_state(id)? != "off" {
            return Err("Shut down the machine before exporting its appliance".into());
        }
        let machine = self.get(id).map_err(|e| e.to_string())?;
        if !machine.data_disks.is_empty() {
            return Err("Appliance export holds one disk. A machine with data disks cannot be exported.".into());
        }
        lease.export_appliance(&machine.config, destination, mode).map_err(|e| e.to_string())
    }

    #[cfg(not(qemu_host))]
    pub fn export_appliance(&self, _: MachineId, _: &Path, _: ApplianceExport) -> Result<PathBuf, String> {
        Err("Appliance export requires a QEMU disk, on Linux x86-64, an Apple silicon Mac or Windows x64".into())
    }

    #[cfg(not(qemu_host))]
    pub fn export_disk(&self, _: MachineId, _: &Path) -> Result<DiskExport, String> {
        Err("Disk export requires a QEMU disk, on Linux x86-64, an Apple silicon Mac or Windows x64".into())
    }
}
