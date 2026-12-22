//! The opt-in remote display of a QEMU disk guest on Linux x86-64 or an Apple silicon Mac. Only the port and address are saved.
//! The password is asked for each time the listener is opened and goes straight to QEMU.
use super::{Error, MachineId, Manager, RemoteDisplay};

const EXPOSED: &str = "This address lets other computers reach the guest's screen and keyboard with a weak password and no encryption. Confirm the exposure separately, or use 127.0.0.1 with an SSH tunnel.";

impl Manager {
    /// Save or clear the port and address. QEMU reads neither at start, so this works while the
    /// guest runs and opens nothing by itself.
    pub fn set_remote_display(&mut self, id: MachineId, setting: Option<RemoteDisplay>) -> Result<(), Error> {
        // A Mac has it for the disks QEMU runs only. Turning it off works everywhere.
        if setting.is_some() && cfg!(target_os = "macos") {
            self.remote_display_offered(id).map_err(Error::ManagedDisk)?;
        }
        let mut next = self.library.clone();
        let machine = next.machines.iter_mut().find(|m| m.id == id).ok_or(Error::Missing(id))?;
        // Leave the default address out, so the file says the same thing in one way.
        machine.config.remote_display =
            setting.map(|s| RemoteDisplay { address: s.address.filter(|a| *a != RemoteDisplay::LOOPBACK), ..s });
        self.commit(next)
    }

    /// Open the saved listener on a running disk guest. Any address but 127.0.0.1 needs
    /// `exposure_confirmed` every time. Returns the address and port now listening.
    pub fn open_remote_display(
        &self,
        id: MachineId,
        password: &str,
        exposure_confirmed: bool,
    ) -> Result<String, String> {
        let setting = self.get(id).map_err(|e| e.to_string())?.config.remote_display;
        let setting = setting.ok_or("The remote display is off for this machine. Choose a port first.")?;
        if setting.exposed() && !exposure_confirmed {
            return Err(EXPOSED.into());
        }
        self.listen_remote_display(id, &setting, password)
    }

    /// Close the listener of a running guest, disconnect its clients and clear the setting.
    pub fn turn_off_remote_display(&mut self, id: MachineId) -> Result<(), String> {
        let closed = if self.is_running(id) { self.close_remote_display(id) } else { Ok(()) };
        self.set_remote_display(id, None).map_err(|e| e.to_string())?;
        closed
    }
}

impl Manager {
    /// Whether a start from this machine's disk can open a remote display here, and if not, why. QEMU has one
    /// for the disks it runs on Linux x86-64 and on an Apple silicon Mac.
    pub fn remote_display_offered(&self, id: MachineId) -> Result<(), String> {
        self.qemu_disk_feature(id, "The remote display is")
    }
}

#[cfg(any(all(target_os = "linux", target_arch = "x86_64"), all(target_os = "macos", target_arch = "aarch64")))]
impl Manager {
    /// Where other VNC clients can reach a running guest right now, read from QEMU. None while closed.
    pub fn remote_display(&self, id: MachineId) -> Result<Option<String>, String> {
        Ok(self.instance(id)?.remote_display()?.map(|address| address.to_string()))
    }
    fn listen_remote_display(&self, id: MachineId, setting: &RemoteDisplay, password: &str) -> Result<String, String> {
        self.instance(id)?.open_remote_display(setting, password).map(|address| address.to_string())
    }
    /// Stop listening and disconnect the clients, keeping the setting.
    pub fn close_remote_display(&self, id: MachineId) -> Result<(), String> {
        self.instance(id)?.close_remote_display()
    }
}

#[cfg(not(any(all(target_os = "linux", target_arch = "x86_64"), all(target_os = "macos", target_arch = "aarch64"))))]
impl Manager {
    pub fn remote_display(&self, _: MachineId) -> Result<Option<String>, String> {
        Err(UNSUPPORTED.into())
    }
    fn listen_remote_display(&self, _: MachineId, _: &RemoteDisplay, _: &str) -> Result<String, String> {
        Err(UNSUPPORTED.into())
    }
    pub fn close_remote_display(&self, _: MachineId) -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }
}
#[cfg(not(any(all(target_os = "linux", target_arch = "x86_64"), all(target_os = "macos", target_arch = "aarch64"))))]
const UNSUPPORTED: &str = "A remote display requires a Linux x86-64 host or an Apple silicon Mac.";

#[cfg(test)]
mod tests {
    use super::{Manager, RemoteDisplay};
    use crate::Definition;
    use std::fs;

    #[test]
    fn the_setting_is_saved_without_a_password_and_exposure_needs_its_own_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.json");
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), ..Default::default() }).unwrap();
        let untouched = fs::read(&path).unwrap();
        assert!(manager.open_remote_display(id, "synth-01", true).unwrap_err().contains("is off"));
        // 127.0.0.1 is the default and is not written.
        let local = RemoteDisplay { port: 5901, address: Some(RemoteDisplay::LOOPBACK) };
        // A Mac without QEMU gives this machine an Apple disk, which has no remote display: saving one is refused.
        if cfg!(target_os = "macos") && manager.remote_display_offered(id).is_err() {
            assert!(manager.set_remote_display(id, Some(local)).is_err());
            assert_eq!(fs::read(&path).unwrap(), untouched);
            return;
        }
        manager.set_remote_display(id, Some(local)).unwrap();
        manager.reload().unwrap();
        assert_eq!(manager.get(id).unwrap().config.remote_display, Some(RemoteDisplay { port: 5901, address: None }));
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("remote_display") && !saved.contains("address") && !saved.contains("synth"), "{saved}");
        // Nothing runs, so the request gets past the checks and fails at the guest.
        let stopped = manager.open_remote_display(id, "synth-01", false).unwrap_err();
        assert!(!stopped.contains("Confirm"), "{stopped}");
        assert!(manager.set_remote_display(id, Some(RemoteDisplay { port: 80, address: None })).is_err());
        let wide = RemoteDisplay { port: 5901, address: Some("0.0.0.0".parse().unwrap()) };
        manager.set_remote_display(id, Some(wide)).unwrap();
        assert!(manager.open_remote_display(id, "synth-01", false).unwrap_err().contains("Confirm the exposure"));
        assert!(!manager.open_remote_display(id, "synth-01", true).unwrap_err().contains("Confirm the exposure"));
        // Turning it off leaves the library as it was before the setting existed.
        manager.turn_off_remote_display(id).unwrap();
        assert_eq!(fs::read(&path).unwrap(), untouched);
    }
}
