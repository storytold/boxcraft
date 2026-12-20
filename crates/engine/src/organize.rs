//! Library organisation: groups, favorites, list order and start times. None of it touches a disk.
use super::{Error, Machine, MachineId, Manager, Sort};
use std::collections::HashMap;

/// Seconds since the Unix epoch, or nothing when the host clock is set before it.
pub(crate) fn now() -> Option<u64> {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs())
}

impl Manager {
    /// When each machine last started from disk or began a guided install on this computer.
    /// The times live beside the library, not in it, so a boot never rewrites the inventory.
    pub fn last_starts(&self) -> HashMap<MachineId, u64> {
        boxcraft_io::starts(&self.path)
    }

    /// Record a start that just succeeded. Best effort: a start never fails because its time could not be written.
    pub fn note_start(&self, id: MachineId) {
        if let Some(secs) = now() {
            let _ = boxcraft_io::record_start(&self.path, id, secs, |id| self.get(id).is_ok());
        }
    }

    /// Move a machine to a group (empty for none) or flag it as a favorite. Only the inventory
    /// changes, so this works while the machine runs and never opens its disk.
    pub fn organize(&mut self, id: MachineId, group: Option<String>, favorite: Option<bool>) -> Result<(), Error> {
        let mut config = self.get(id)?.config.clone();
        if let Some(group) = group {
            config.group = group;
        }
        if let Some(favorite) = favorite {
            config.favorite = favorite;
        }
        self.update(id, config)
    }

    /// Group names in use, sorted without regard to case.
    pub fn groups(&self) -> Vec<&str> {
        let mut groups: Vec<_> =
            self.machines().iter().map(|m| m.config.group.as_str()).filter(|g| !g.is_empty()).collect();
        groups.sort_by_key(|group| (group.to_lowercase(), *group));
        groups.dedup();
        groups
    }

    /// The list as both clients show it: ungrouped machines, then each group by name. Inside a
    /// group favorites come first, then the chosen order. `starts` comes from `last_starts`.
    pub fn listing(&self, sort: Sort, starts: &HashMap<MachineId, u64>) -> Vec<&Machine> {
        let mut machines: Vec<_> = self.machines().iter().collect();
        // A stable sort keeps the saved order for "Added" and between equal keys.
        match sort {
            Sort::Added => {}
            Sort::Name => machines.sort_by_key(|m| m.config.name.to_lowercase()),
            Sort::Started => machines.sort_by_key(|m| std::cmp::Reverse(starts.get(&m.id))),
        }
        machines.sort_by_key(|m| (m.config.group.to_lowercase(), m.config.group.as_str(), !m.config.favorite));
        machines
    }
}

#[cfg(test)]
mod tests {
    use crate::{Definition, Manager, Sort};

    #[test]
    fn groups_favorites_and_start_times_order_the_list_without_rewriting_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lab.json");
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let mut add = |name: &str, group: &str| {
            manager.create(Definition { name: name.into(), group: group.into(), ..Default::default() }).unwrap()
        };
        let (zed, build, alpha, web) = (add("Zed", ""), add("Build", "Work"), add("alpha", ""), add("Web", "Work"));
        assert!(manager.get(zed).unwrap().created.is_some());
        assert!(manager.last_starts().is_empty());
        let names = |manager: &Manager, sort| {
            let starts = manager.last_starts();
            manager.listing(sort, &starts).iter().map(|m| m.config.name.clone()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(names(&manager, Sort::Added), "Zed alpha Build Web");
        assert_eq!(names(&manager, Sort::Name), "alpha Zed Build Web");

        let saved = std::fs::read(&path).unwrap();
        manager.note_start(web);
        manager.note_start(alpha);
        manager.note_start(crate::MachineId::new_v4());
        assert_eq!(std::fs::read(&path).unwrap(), saved, "a start leaves the inventory alone");
        let starts = manager.last_starts();
        assert_eq!(starts.len(), 2, "unknown machines are dropped");
        assert!(starts[&web] >= manager.get(web).unwrap().created.unwrap());
        // Started machines lead their group. Never-started ones keep the saved order.
        assert_eq!(names(&manager, Sort::Started), "alpha Zed Web Build");

        manager.organize(zed, Some("Work".into()), Some(true)).unwrap();
        manager.organize(build, Some(String::new()), None).unwrap();
        assert_eq!(names(&manager, Sort::Name), "alpha Build Zed Web");
        assert_eq!(manager.groups(), ["Work"]);
        assert!(manager.organize(zed, Some(" padded".into()), None).is_err());
        assert_eq!(manager.get(zed).unwrap().config.group, "Work");
        assert!(manager.organize(crate::MachineId::new_v4(), None, Some(true)).is_err());

        std::fs::write(dir.path().join("lab.json.starts.json"), "not json").unwrap();
        assert!(manager.last_starts().is_empty());
    }
}
