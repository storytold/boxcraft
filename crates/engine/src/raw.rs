//! One machine's definition as JSON for advanced edits. Inventory rules still apply.
use super::{Machine, MachineId, Manager};

impl Manager {
    /// The stored definition, exactly as the inventory holds it.
    pub fn raw_config(&self, id: MachineId) -> Result<String, String> {
        serde_json::to_string_pretty(self.get(id).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    /// Replace the settings and forwarding rules of a stopped machine. The ID, the disk entry,
    /// the creation time and shared folders are fixed, and an attached disk still fixes capacity, architecture and firmware.
    pub fn set_raw_config(&mut self, id: MachineId, json: &str) -> Result<(), String> {
        let current = self.get(id).map_err(|e| e.to_string())?;
        if json.len() > 65_536 {
            return Err("A machine definition is at most 64 KiB of JSON".into());
        }
        let edited: Machine = serde_json::from_str(json).map_err(|e| format!("Invalid machine definition. {e}"))?;
        if edited.id != id {
            return Err("The machine ID cannot be changed".into());
        }
        if edited.disk != current.disk {
            return Err(
                "The disk entry cannot be edited. Attach, recover or remove a disk with its own command.".into()
            );
        }
        if edited.data_disks != current.data_disks {
            return Err("Data disks cannot be edited here. Add or remove one with its own command.".into());
        }
        if current.disk.is_some() && edited.config.secure_boot != current.config.secure_boot {
            return Err(super::SECURE_BOOT_OWN_STEP.into());
        }
        if edited.created != current.created {
            return Err("The creation time cannot be edited".into());
        }
        if edited.shares != current.shares {
            return Err(
                "Shared folders cannot be edited here. Their own page and command check each host folder.".into()
            );
        }
        if self.is_running(id) {
            return Err("Shut down the machine before editing its configuration".into());
        }
        let _lease = self.edit_guard(id).map_err(|e| e.to_string())?;
        let mut next = self.library.clone();
        *next.machines.iter_mut().find(|m| m.id == id).ok_or("Machine not found")? = edited;
        self.commit(next).map_err(|e| e.to_string())
    }

    /// Preview of the QEMU arguments for a start from disk with the saved definition.
    /// Media and devices chosen at start and the saved disc are not part of it, and nothing is launched.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub fn qemu_preview(&self, id: MachineId) -> Result<Vec<String>, String> {
        if self.is_running(id) {
            return Err("Shut down the machine to preview its start command".into());
        }
        let lease = self.lease(id)?;
        let machine = self.get(id).map_err(|e| e.to_string())?;
        boxcraft_host::managed::preview(&boxcraft_host::managed::Boot {
            id,
            config: &machine.config,
            dir: &lease.dir,
            image: &lease.image,
            // The preview names the secret object. It never holds a passphrase.
            key: lease.encrypted.then_some(""),
            data: &lease.data,
            forwards: &machine.forwards,
            shares: &machine.shares,
            efi: lease.efi.as_ref(),
            devices: &Default::default(),
            optical: None,
            installer: false,
            floppy: None,
            setup: None,
        })
    }

    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    pub fn qemu_preview(&self, _: MachineId) -> Result<Vec<String>, String> {
        Err("BoxCraft starts QEMU for disk guests on Linux x86-64 only".into())
    }
}

#[cfg(test)]
mod tests {
    use crate::{Definition, Manager, Network};
    use serde_json::{Value, json};

    #[test]
    fn raw_edits_pass_the_same_checks_as_the_inventory_and_keep_identity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.json");
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), ..Default::default() }).unwrap();
        let other = manager.create(Definition { name: "Other".into(), ..Default::default() }).unwrap();
        let mut stale = Manager::open(Some(path.clone())).unwrap();
        let raw = manager.raw_config(id).unwrap();
        let change = |edit: &dyn Fn(&mut Value)| {
            let mut value: Value = serde_json::from_str(&raw).unwrap();
            edit(&mut value);
            value.to_string()
        };
        let valid = change(&|v| {
            v["config"]["memory_mib"] = json!(4096);
            v["config"]["network"] = json!("nat");
            v["forwards"] = json!([{"protocol": "tcp", "host_port": 2222, "guest_port": 22}]);
        });
        let disk = json!({"id": other, "gib": 30, "architecture": "x86_64", "firmware": "bios"});
        let before = std::fs::read(&path).unwrap();
        for (bad, reason) in [
            (change(&|v| v["notes"] = json!("x")), "unknown field"),
            (change(&|v| v["config"]["cpu_model"] = json!("host")), "unknown field"),
            (change(&|v| v["id"] = json!(other)), "ID"),
            (change(&|v| v["created"] = json!(1)), "creation time"),
            (change(&|v| v["disk"] = disk.clone()), "disk entry"),
            (change(&|v| v["data_disks"] = json!([{"id": other, "gib": 1}])), "Data disks"),
            (change(&|v| v["shares"] = json!([{"tag": "docs", "path": "/", "read_only": true}])), "Shared folders"),
            (change(&|v| v["config"]["cpus"] = json!(0)), "virtual CPUs"),
            (change(&|v| v["config"]["name"] = json!("other")), "name already exists"),
            (
                change(&|v| v["forwards"] = json!([{"protocol": "tcp", "host_port": 80, "guest_port": 22}])),
                "host ports",
            ),
            ("{".into(), "Invalid machine definition"),
        ] {
            let error = manager.set_raw_config(id, &bad).unwrap_err();
            assert!(error.contains(reason), "{error}");
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        stale.set_raw_config(id, &valid).unwrap();
        // A writer that loaded the library before that save must reload first.
        assert!(manager.set_raw_config(id, &valid).is_err());
        manager.reload().unwrap();
        let machine = manager.get(id).unwrap();
        assert_eq!((machine.config.memory_mib, machine.config.network), (4096, Network::Nat));
        assert_eq!(machine.forwards.len(), 1);
        assert_eq!(manager.raw_config(id).unwrap(), serde_json::to_string_pretty(machine).unwrap());
        assert!(manager.qemu_preview(id).is_err(), "no disk, no command");
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires qemu-img"]
    fn an_attached_disk_fixes_its_profile_and_previews_without_starting() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = Manager::open(Some(dir.path().join("lab.json"))).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), disk_gib: 1, ..Default::default() }).unwrap();
        manager.allocate_disk(id).unwrap();
        let raw = manager.raw_config(id).unwrap();
        let error = manager.set_raw_config(id, &raw.replace("\"disk_gib\": 1", "\"disk_gib\": 2")).unwrap_err();
        assert!(error.contains("attached disk fixes"), "{error}");
        manager.set_raw_config(id, &raw.replace("\"cpus\": 1", "\"cpus\": 2")).unwrap();
        let argv = manager.qemu_preview(id).unwrap();
        assert!(argv[0].ends_with("qemu-system-x86_64"), "{}", argv[0]);
        assert!(argv.windows(2).any(|pair| pair == ["-smp", "2"]));
        assert!(argv.contains(&"BoxCraft-SESSION".to_owned()));
        assert!(!dir.path().read_dir().unwrap().flatten().any(|e| e.path().join("runtime.json").exists()));
    }
}
