//! NAT preferences persist independently from the currently selected network mode.
use super::{Error, Forward, MachineId, Manager};

/// Whether this host applies port rules. Only QEMU on Linux x86-64 does, so a client refuses to save
/// new rules elsewhere with this reason. Clearing them stays possible everywhere.
pub fn forwards_host() -> Result<(), &'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok(())
    } else {
        Err("Port forwarding requires a Linux x86-64 host. Rules saved elsewhere are kept and stay inactive here.")
    }
}

impl Manager {
    /// Replace all rules after verifying the machine is idle and the library is current.
    pub fn set_forwards(&mut self, id: MachineId, forwards: Vec<Forward>) -> Result<(), Error> {
        let _lease = self.edit_guard(id)?;
        let mut next = self.library.clone();
        let machine = next.machines.iter_mut().find(|m| m.id == id).ok_or(Error::Missing(id))?;
        machine.forwards = forwards;
        self.commit(next)
    }
}

#[cfg(test)]
mod tests {
    use super::{Forward, Manager};
    use crate::{Definition, Network, Transport};
    use std::fs;

    #[test]
    fn rules_follow_the_machine_and_reject_conflicting_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.json");
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), ..Default::default() }).unwrap();
        let mut stale = Manager::open(Some(path.clone())).unwrap();
        let tcp = Forward { protocol: Transport::Tcp, host_port: 2222, guest_port: 22 };
        let udp = Forward { protocol: Transport::Udp, ..tcp };
        manager.set_forwards(id, vec![tcp, udp]).unwrap();
        assert!(stale.set_forwards(id, vec![]).is_err());
        // A QEMU disk has the Internal network on Linux only, and off Linux it is refused when saved.
        let internal_refused = manager.runs_on_qemu(id) && cfg!(not(target_os = "linux"));
        for network in [Network::Nat, Network::HostOnly, Network::Internal, Network::Disconnected] {
            let mut config = manager.get(id).unwrap().config.clone();
            config.network = network;
            if network == Network::Internal && internal_refused {
                assert!(manager.update(id, config).unwrap_err().to_string().starts_with("The Internal network"));
                continue;
            }
            manager.update(id, config).unwrap();
            manager.reload().unwrap();
            assert_eq!(manager.get(id).unwrap().forwards, [tcp, udp]);
        }
        let before = fs::read(&path).unwrap();
        for bad in [
            vec![tcp, Forward { guest_port: 23, ..tcp }],
            vec![Forward { host_port: 1023, ..udp }],
            vec![Forward { guest_port: 0, ..tcp }],
            (2000..2033).map(|host_port| Forward { host_port, ..tcp }).collect(),
        ] {
            assert!(manager.set_forwards(id, bad).is_err());
            assert_eq!(manager.get(id).unwrap().forwards, [tcp, udp]);
            assert_eq!(fs::read(&path).unwrap(), before);
        }
        manager.set_forwards(id, vec![]).unwrap();
        assert!(!fs::read_to_string(path).unwrap().contains("forwards"));
    }

    #[test]
    fn clipboard_sharing_is_off_until_chosen_and_unknown_choices_fail_closed() {
        use crate::Clipboard;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.json");
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), ..Default::default() }).unwrap();
        assert!(manager.get(id).unwrap().config.clipboard.is_off());
        assert!(!fs::read_to_string(&path).unwrap().contains("clipboard"));
        let one_way = Clipboard { to_guest: true, to_host: false };
        let config = Definition { clipboard: one_way, ..manager.get(id).unwrap().config.clone() };
        // A QEMU disk shares the clipboard on Linux and a Mac, and elsewhere it is refused when saved. A
        // library saved on those hosts still holds it.
        if manager.runs_on_qemu(id) && cfg!(not(any(target_os = "linux", target_os = "macos"))) {
            assert!(manager.update(id, config).unwrap_err().to_string().starts_with("Clipboard sharing"));
            let saved = fs::read_to_string(&path).unwrap();
            let shared =
                saved.replacen("\"name\": \"Lab\"", "\"name\": \"Lab\", \"clipboard\": {\"to_guest\": true}", 1);
            assert_ne!(saved, shared);
            fs::write(&path, shared).unwrap();
        } else {
            manager.update(id, config).unwrap();
        }
        manager.reload().unwrap();
        assert_eq!(manager.get(id).unwrap().config.clipboard, one_way);
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("\"to_guest\": true") && !saved.contains("to_host"));
        fs::write(&path, saved.replace("\"to_guest\": true", "\"to_guest\": true, \"files\": true")).unwrap();
        assert!(manager.reload().is_err());
    }

    #[test]
    fn the_tpm_is_off_until_chosen_and_then_snapshots_and_exports_are_refused() {
        use crate::SnapshotAction::Create;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.json");
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), ..Default::default() }).unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("tpm"));
        // Without the TPM these fail for another reason: the machine has no disk.
        assert!(!manager.snapshots(id).unwrap_err().contains("TPM"));
        manager.update(id, Definition { tpm: true, ..manager.get(id).unwrap().config.clone() }).unwrap();
        manager.reload().unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("\"tpm\": true"));
        #[cfg_attr(not(all(target_os = "linux", target_arch = "x86_64")), allow(unused_mut))]
        let mut refused = vec![
            manager.snapshots(id).map(drop),
            manager.snapshot(id, "Before", Create),
            manager.rename_snapshot(id, "Before", "After"),
        ];
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        refused.extend([
            manager.export_disk(id, &dir.path().join("out.vdi"), Default::default()).map(drop),
            manager
                .export_appliance(id, &dir.path().join("out.ova"), crate::ApplianceExport::Ova, Default::default())
                .map(drop),
        ]);
        for result in refused {
            assert!(result.unwrap_err().contains("cannot include this machine's TPM state"));
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "only the library and its lock");
    }

    #[test]
    fn traffic_capture_needs_a_running_disk_guest_and_never_takes_a_path() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = Manager::open(Some(dir.path().join("lab.json"))).unwrap();
        let id =
            manager.create(Definition { name: "Lab".into(), network: Network::Nat, ..Default::default() }).unwrap();
        assert!(manager.captures(id).is_err() && manager.captures_dir(id).is_err());
        assert!(manager.capture_traffic(id, true).is_err() && manager.capture_traffic(id, false).is_err());
        let outside = dir.path().join("lab.json");
        assert!(manager.delete_capture(id, outside.to_str().unwrap()).is_err() && outside.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "only the library and its lock");
    }

    #[test]
    fn edited_json_cannot_bind_outside_loopback_or_skip_port_validation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.json");
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), ..Default::default() }).unwrap();
        manager.set_forwards(id, vec!["tcp:2222:22".parse().unwrap()]).unwrap();
        let valid = fs::read_to_string(&path).unwrap();
        let field = "\"host_port\": 2222";
        assert!(valid.contains(field));
        for replacement in ["\"host_port\": 0", "\"host_port\": 2222, \"bind\": \"0.0.0.0\""] {
            fs::write(&path, valid.replace(field, replacement)).unwrap();
            assert!(manager.reload().is_err());
        }
        assert_eq!(manager.get(id).unwrap().forwards[0].host_port, 2222);
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires qemu-img"]
    fn busy_disk_refuses_changes_and_clones_have_no_listeners() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.json");
        let mut manager = Manager::open(Some(path)).unwrap();
        let id = manager
            .create(Definition { name: "Source".into(), disk_gib: 1, network: Network::Nat, ..Default::default() })
            .unwrap();
        manager.allocate_disk(id).unwrap();
        let rule = "tcp:2222:22".parse().unwrap();
        manager.set_forwards(id, vec![rule]).unwrap();
        let lease = manager.lease(id).unwrap();
        assert!(manager.set_forwards(id, vec![]).is_err());
        drop(lease);
        let clone = manager.clone_machine(id, "Copy".into()).unwrap();
        assert!(manager.get(clone).unwrap().forwards.is_empty());
        assert_eq!(manager.get(id).unwrap().forwards, [rule]);
    }
}
