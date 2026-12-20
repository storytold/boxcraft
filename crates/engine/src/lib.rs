//! Shared operations for interactive and headless clients.
mod export;
mod guest_tools;
pub use export::{ApplianceExport, DiskExport};
pub use guest_tools::{GuestTools, PACKAGES as GUEST_PACKAGES, SCOPE as GUEST_TOOLS_SCOPE, guest_tools};
mod network;
mod persistent;
mod raw;
mod setup;
mod shares;
mod storage;
pub use boxcraft_io::storage::{DiskLease, SnapshotAction};
pub use boxcraft_model::{Disk, Forward, Share, Transport};
pub use setup::{SetupPlan, plan_install};
use std::path::{Path, PathBuf};
pub use storage::DiskRemoval;
use thiserror::Error;

pub use boxcraft_host::{
    Activity, Console, Control, Device, Frame, GpuReadiness, GuestKey, Host, LiveSession, Notice, Passthrough, Status,
    boot_desktop, boot_emulated, boot_with_devices, check_vm_creation, compatibility, devices, gpu_readiness,
    open_hypervisor_setup,
};
pub use boxcraft_io::catalog;
pub use boxcraft_io::guided;
pub use boxcraft_io::osinfo;
pub use boxcraft_io::{Appliance, inspect};
use boxcraft_model::Library;
pub use boxcraft_model::{Architecture, Clipboard, Definition, DisplayAdapter, Firmware, Machine, MachineId, Network};

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Storage(#[from] boxcraft_io::Error),
    #[error("No machine with ID {0}. Reload to see current definitions.")]
    Missing(MachineId),
    #[error("{0}")]
    ManagedDisk(String),
}

pub struct Manager {
    path: PathBuf,
    library: Library,
}

impl Manager {
    pub fn open(path: Option<PathBuf>) -> Result<Self, Error> {
        let path = boxcraft_io::library_path(path)?;
        let library = boxcraft_io::load(&path)?;
        Ok(Self { path, library })
    }

    pub fn reload(&mut self) -> Result<(), Error> {
        self.library = boxcraft_io::load(&self.path)?;
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn machines(&self) -> &[Machine] {
        &self.library.machines
    }

    pub fn get(&self, id: MachineId) -> Result<&Machine, Error> {
        self.machines().iter().find(|m| m.id == id).ok_or(Error::Missing(id))
    }

    pub fn create(&mut self, config: Definition) -> Result<MachineId, Error> {
        let id = MachineId::new_v4();
        let mut next = self.library.clone();
        next.machines.push(Machine { id, config, disk: None, forwards: Vec::new(), shares: Vec::new() });
        self.commit(next)?;
        Ok(id)
    }

    pub fn update(&mut self, id: MachineId, config: Definition) -> Result<(), Error> {
        let mut next = self.library.clone();
        let _lease = self.edit_guard(id)?;
        let machine = next.machines.iter_mut().find(|m| m.id == id).ok_or(Error::Missing(id))?;
        machine.config = config;
        self.commit(next)
    }

    pub fn boot_live(&self, id: MachineId, iso: &Path) -> Result<LiveSession, String> {
        let machine = self.get(id).map_err(|err| err.to_string())?;
        boxcraft_host::boot_live(&machine.config, iso)
    }

    pub fn remove(&mut self, id: MachineId) -> Result<(), Error> {
        let _lease = self.edit_guard(id)?;
        let mut next = self.library.clone();
        next.machines.retain(|m| m.id != id);
        self.commit(next)
    }

    fn commit(&mut self, next: Library) -> Result<(), Error> {
        boxcraft_io::save(&self.path, &self.library, &next)?;
        self.library = next;
        Ok(())
    }
}
