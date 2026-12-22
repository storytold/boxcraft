//! Host folders a disk guest may mount. Nothing is mounted for the guest.
use super::{Error, MachineId, Manager, Share};

/// Whether this host serves shared folders: QEMU on Linux x86-64 and Apple's framework do, Hyper-V has
/// no backend for them. A client refuses to save new folders elsewhere with this reason.
pub fn shares_host() -> Result<(), &'static str> {
    if cfg!(any(all(target_os = "linux", target_arch = "x86_64"), all(target_os = "macos", target_arch = "aarch64"))) {
        Ok(())
    } else {
        Err(
            "Shared folders require a Linux x86-64 or Apple silicon host. Folders saved elsewhere are kept and stay inactive here.",
        )
    }
}

impl Manager {
    /// Replace the whole list while the machine is idle. Links are resolved now, so the saved
    /// path names the folder the user reviewed and launch can refuse one that changed.
    pub fn set_shares(&mut self, id: MachineId, shares: Vec<Share>) -> Result<(), Error> {
        let _lease = self.edit_guard(id)?;
        let mut next = self.library.clone();
        let machine = next.machines.iter_mut().find(|m| m.id == id).ok_or(Error::Missing(id))?;
        machine.shares = shares.into_iter().map(resolve).collect::<Result<_, _>>()?;
        self.commit(next)
    }

    /// Whether this machine's guest mounts its shares over virtiofs, which Apple's framework serves,
    /// and not over 9p, which QEMU serves. The engine that runs the disk decides. Without a disk,
    /// the disk the machine would get here by default does.
    pub fn shares_over_virtiofs(&self, id: MachineId) -> bool {
        match self.disk_engine(id) {
            Some(engine) => engine == crate::DiskEngine::Apple,
            None => {
                cfg!(target_os = "macos")
                    && !self.get(id).is_ok_and(|m| {
                        matches!(crate::storage::new_disk(&m.config, crate::EngineChoice::Automatic), Ok((_, true)))
                    })
            }
        }
    }
}

fn resolve(mut share: Share) -> Result<Share, Error> {
    share.validate().map_err(boxcraft_io::Error::from)?;
    share.path = std::fs::canonicalize(&share.path)
        .ok()
        .filter(|path| path.is_dir())
        .and_then(|path| path.into_os_string().into_string().ok())
        .ok_or_else(|| Error::ManagedDisk(format!("{} is not an existing folder with a UTF-8 path", share.path)))?;
    Ok(share)
}

// Uses a Unix symlink, and shares only launch on Linux and macOS.
#[cfg(all(test, unix))]
mod tests {
    use super::{Manager, Share};
    use crate::Definition;
    use std::fs;

    #[test]
    fn shares_resolve_existing_folders_and_leave_the_library_alone_on_rejection() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("lab.json");
        fs::create_dir(root.join("docs")).unwrap();
        fs::write(root.join("file"), "").unwrap();
        std::os::unix::fs::symlink(root.join("docs"), root.join("link")).unwrap();
        let share = |tag: &str, name: &str, read_only| Share {
            tag: tag.into(),
            path: root.join(name).to_str().unwrap().into(),
            read_only,
        };
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let id = manager.create(Definition { name: "Lab".into(), ..Default::default() }).unwrap();
        manager.set_shares(id, vec![share("docs", "link", true)]).unwrap();
        manager.reload().unwrap();
        assert_eq!(manager.get(id).unwrap().shares, [share("docs", "docs", true)]);
        let before = fs::read(&path).unwrap();
        for bad in [
            vec![share("gone", "missing", true)],
            vec![share("file", "file", true)],
            vec![share("bad tag", "docs", true)],
            vec![share("a", "docs", true), share("b", "link", false)],
            vec![share("a", "docs", true), share("A", "", true)],
        ] {
            assert!(manager.set_shares(id, bad).is_err());
            assert_eq!(fs::read(&path).unwrap(), before);
        }
        // Unknown fields fail closed when the file is edited by hand.
        let text = String::from_utf8(before.clone()).unwrap();
        fs::write(&path, text.replace("\"read_only\": true", "\"read_only\": true, \"security_model\": \"x\""))
            .unwrap();
        assert!(manager.reload().is_err());
        // Leaving the flag out of a hand-written file must not make the folder writable.
        let flag = text.find("\"read_only\": true").unwrap();
        let comma = text[..flag].rfind(',').unwrap();
        fs::write(&path, format!("{}{}", &text[..comma], &text[flag + 17..])).unwrap();
        manager.reload().unwrap();
        assert!(manager.get(id).unwrap().shares[0].read_only);
        fs::write(&path, &before).unwrap();
        manager.reload().unwrap();
        manager.set_shares(id, vec![]).unwrap();
        assert!(!fs::read_to_string(path).unwrap().contains("shares"));
    }
}
