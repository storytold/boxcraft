//! Settings a start from disk refuses on this host, refused already when they are saved.
use super::{Definition, MachineId, Manager};

impl Manager {
    /// The first setting of `next` that a start from this machine's disk refuses here and that `saved` did not
    /// already have: the member of the definition it is about and the reason `start` gives. A definition saved on
    /// another host or by an older version keeps its other settings editable and is refused at start instead.
    /// Only a QEMU disk is checked: the one the machine has, or without one the one it would get here.
    pub(crate) fn unstartable(
        &self,
        id: Option<MachineId>,
        saved: Option<&Definition>,
        next: &Definition,
    ) -> Option<(&'static str, String)> {
        let before = saved.map(unsupported).unwrap_or_default();
        let added = unsupported(next).into_iter().find(|refusal| !before.contains(refusal))?;
        self.qemu_runs(id, next).then_some(added)
    }

    /// Whether QEMU runs this machine's disk on this host: the disk it has, or without one the disk it would get.
    pub fn runs_on_qemu(&self, id: MachineId) -> bool {
        self.get(id).is_ok_and(|machine| self.qemu_runs(Some(id), &machine.config))
    }

    fn qemu_runs(&self, id: Option<MachineId>, config: &Definition) -> bool {
        match id.filter(|&id| self.get(id).is_ok_and(|machine| machine.disk.is_some())) {
            Some(id) => self.disk_engine(id) == Some(crate::DiskEngine::Qemu),
            None => matches!(crate::storage::new_disk(config, crate::EngineChoice::Automatic), Ok((_, true))),
        }
    }
}

/// What a QEMU disk guest of this definition cannot have on this host, from the check every start makes.
fn unsupported(config: &Definition) -> Vec<(&'static str, String)> {
    #[cfg(qemu_host)]
    return boxcraft_host::managed::unsupported(config);
    #[cfg(not(qemu_host))]
    {
        let _ = config;
        Vec::new()
    }
}
