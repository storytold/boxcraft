//! Persistent guests share a lifecycle between the desktop and CLI.
use super::{Control, Frame, LiveSession, MachineId, Manager, Passthrough};
use std::path::Path;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux {
    use super::{Control, LiveSession, MachineId, Manager, Passthrough, Path};
    use crate::{Architecture, Firmware, guided};
    use boxcraft_host::managed::{self, Boot, Instance, Setup};

    impl Manager {
        fn instance(&self, id: MachineId) -> Result<Instance, String> {
            if self.get(id).map_err(|err| err.to_string())?.disk.is_none() {
                return Err("No disk attached".into());
            }
            Instance::load(&self.disk_dir(id)?, id)
        }
        pub fn activity(&self, id: MachineId) -> Result<crate::Activity, String> {
            self.instance(id)?.activity()
        }
        /// A read-only display connection leaves the interactive console in place.
        pub fn capture(&self, id: MachineId) -> Result<super::Frame, String> {
            self.instance(id)?.capture()
        }
        pub fn is_running(&self, id: MachineId) -> bool {
            self.instance(id).is_ok_and(|r| r.running())
        }
        pub fn machine_state(&self, id: MachineId) -> Result<String, String> {
            if !self.disk_dir(id)?.join("runtime.json").try_exists().map_err(|e| e.to_string())? {
                return Ok("off".into());
            }
            self.instance(id)?.state()
        }
        pub fn reconnect(&self, id: MachineId) -> Result<LiveSession, String> {
            self.instance(id)?.attach()
        }
        pub fn send_key(&self, id: MachineId, key: crate::GuestKey, confirm: bool) -> Result<(), String> {
            if key.needs_confirmation() && !confirm {
                return Err("Ctrl+Alt+Del can restart a guest. Get approval and confirm before sending.".into());
            }
            self.instance(id)?.send_key(key)
        }
        pub fn control(&self, id: MachineId, action: Control) -> Result<(), String> {
            self.instance(id)?.control(action)
        }
        pub fn install_finished(&self, id: MachineId) -> bool {
            self.instance(id).is_ok_and(|r| r.guided && !r.running() && r.installed())
        }
        pub fn install_state(&self, id: MachineId) -> Option<String> {
            let run = self.instance(id).ok()?;
            if !run.guided {
                return None;
            }
            Some(
                match (run.running(), run.installed()) {
                    (true, false) => "Installing Ubuntu Server offline",
                    (true, true) => "Finishing setup and shutting down",
                    (false, true) => "Setup finished. Start from disk to check your login.",
                    (false, false) => "Setup stopped before completion was confirmed. The disk was kept.",
                }
                .into(),
            )
        }
        pub fn start(&self, id: MachineId, iso: Option<&Path>, devices: &Passthrough) -> Result<LiveSession, String> {
            self.launch(id, iso, devices, None)
        }
        fn launch(
            &self,
            id: MachineId,
            optical: Option<&Path>,
            devices: &Passthrough,
            setup: Option<Setup<'_>>,
        ) -> Result<LiveSession, String> {
            if self.is_running(id) {
                return Err("This machine is running. Reconnect to it instead.".into());
            }
            let lease = self.lease(id)?;
            let machine = self.get(id).map_err(|e| e.to_string())?;
            let config = &machine.config;
            let result = managed::start(Boot {
                id,
                config,
                dir: &lease.dir,
                image: &lease.image,
                forwards: &machine.forwards,
                shares: &machine.shares,
                efi: lease.efi.as_ref(),
                devices,
                optical,
                setup,
            });
            // QEMU has opened all files and acquired its own exclusive image locks.
            drop(lease);
            result
        }
        pub fn install(
            &mut self,
            id: MachineId,
            iso: &Path,
            user: &str,
            hostname: &str,
            password: &str,
            progress: &mut dyn FnMut(&str) -> bool,
        ) -> Result<LiveSession, String> {
            let machine = self.get(id).map_err(|e| e.to_string())?;
            if machine.disk.is_some() {
                return Err("Guided installation requires a new disk. Existing disks cannot be selected.".into());
            }
            let cfg = &machine.config;
            if cfg.architecture.resolved() != Architecture::X86_64
                || crate::compatibility(cfg)? != Firmware::Bios
                || cfg.cpus < 2
                || cfg.memory_mib < 2048
                || cfg.disk_gib < 12
            {
                return Err("Ubuntu Server guided setup needs x86-64, BIOS, two CPUs, 2048 MiB memory and a 12 GiB disk or larger.".into());
            }
            managed::preflight(cfg, true)?;
            let prepared = guided::prepare(iso, user, hostname, password, progress)?;
            if !progress("Creating a new private disk…") {
                return Err("Cancelled before disk allocation".into());
            }
            self.allocate_disk(id)?;
            if !progress("Starting Ubuntu Server setup…") {
                return Err("Setup cancelled. The new empty disk was kept.".into());
            }
            let setup = Setup { kernel: &prepared.kernel, initrd: &prepared.initrd, seed: &prepared.seed };
            self.launch(id, Some(&prepared.iso), &Passthrough::default(), Some(setup))
        }
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
mod unsupported {
    use super::{Control, LiveSession, MachineId, Manager, Passthrough, Path};
    fn unavailable<T>() -> Result<T, String> {
        Err("Disk boot requires a Linux x86-64 host.".into())
    }
    impl Manager {
        pub fn activity(&self, _: MachineId) -> Result<crate::Activity, String> {
            unavailable()
        }
        pub fn capture(&self, _: MachineId) -> Result<super::Frame, String> {
            unavailable()
        }
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        pub fn is_running(&self, _: MachineId) -> bool {
            false
        }
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        pub fn machine_state(&self, _: MachineId) -> Result<String, String> {
            unavailable()
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        pub fn is_running(&self, id: MachineId) -> bool {
            self.machine_state(id).is_ok_and(|state| state == "running")
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        pub fn machine_state(&self, id: MachineId) -> Result<String, String> {
            let machine = self.get(id).map_err(|e| e.to_string())?;
            let running = machine.disk.is_some()
                && boxcraft_io::storage::apple_disk_busy(&self.path, id).map_err(|e| e.to_string())?;
            Ok(if running { "running" } else { "off" }.into())
        }
        pub fn install_finished(&self, _: MachineId) -> bool {
            false
        }
        pub fn install_state(&self, _: MachineId) -> Option<String> {
            None
        }
        pub fn send_key(&self, _: MachineId, _: crate::GuestKey, _: bool) -> Result<(), String> {
            unavailable()
        }
        pub fn control(&self, _: MachineId, _: Control) -> Result<(), String> {
            unavailable()
        }
        pub fn reconnect(&self, _: MachineId) -> Result<LiveSession, String> {
            unavailable()
        }
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        pub fn start(&self, _: MachineId, _: Option<&Path>, _: &Passthrough) -> Result<LiveSession, String> {
            unavailable()
        }

        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        pub fn start(&self, id: MachineId, iso: Option<&Path>, devices: &Passthrough) -> Result<LiveSession, String> {
            if !devices.is_empty() {
                return Err("Device passthrough is unavailable for Apple VM disks".into());
            }
            let lease = self.lease(id)?;
            let (efi, lock) = lease.apple_boot_files().map_err(|e| e.to_string())?;
            let machine = self.get(id).map_err(|e| e.to_string())?;
            boxcraft_host::boot_apple_disk(&machine.config, iso, &efi, lock)
        }
        pub fn install(
            &mut self,
            _: MachineId,
            _: &Path,
            _: &str,
            _: &str,
            _: &str,
            _: &mut dyn FnMut(&str) -> bool,
        ) -> Result<LiveSession, String> {
            unavailable()
        }
    }
}
