//! Host folders offered to a disk guest, over virtio-9p from QEMU and over virtiofs from Apple's
//! framework. The guest mounts them itself.
use super::{Invalid, Machine};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fmt, str::FromStr};

fn read_only() -> bool {
    true
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Share {
    pub tag: String,
    /// Absolute host folder. The engine resolves links before saving.
    pub path: String,
    #[serde(default = "read_only")]
    pub read_only: bool,
}

impl Share {
    pub const MAX: usize = 8;

    pub fn validate(&self) -> Result<(), Invalid> {
        // virtio-9p allows 31 bytes. This alphabet needs no quoting in QEMU options or a guest shell.
        let tag = self.tag.as_bytes();
        if !(1..=31).contains(&tag.len())
            || !tag[0].is_ascii_alphanumeric()
            || !tag.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(Invalid::Share(
                "Use a share tag of 1–31 letters, digits, hyphens or underscores that starts with a letter or digit",
            ));
        }
        if !self.path.starts_with('/')
            || self.path.trim_matches('/').is_empty()
            || self.path.len() > 4096
            || self.path.chars().any(char::is_control)
        {
            return Err(Invalid::Share("Share an absolute host folder other than / with no control characters"));
        }
        Ok(())
    }

    /// What to run in a Linux guest of this host. BoxCraft never mounts the folder itself.
    pub fn mount_command(&self) -> String {
        self.mount_command_for(cfg!(target_os = "macos"))
    }

    /// Apple's framework serves folders over virtiofs. QEMU serves them over 9p.
    fn mount_command_for(&self, virtiofs: bool) -> String {
        let (tag, mode) = (&self.tag, if self.read_only { "ro" } else { "rw" });
        let kind = if virtiofs {
            format!("virtiofs -o {mode}")
        } else {
            format!("9p -o trans=virtio,version=9p2000.L,{mode}")
        };
        format!("sudo mkdir -p /mnt/{tag} && sudo mount -t {kind} {tag} /mnt/{tag}")
    }
}

/// `docs=/home/me/Documents` is read-only. `docs:rw=/home/me/Documents` lets the guest write.
impl FromStr for Share {
    type Err = Invalid;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let format = Invalid::Share("Use docs=/host/folder, or docs:rw=/host/folder to let the guest write");
        let Some((tag, path)) = input.split_once('=') else { return Err(format) };
        let (tag, read_only) = match tag.split_once(':') {
            None => (tag, true),
            Some((tag, "ro")) => (tag, true),
            Some((tag, "rw")) => (tag, false),
            Some(_) => return Err(format),
        };
        let share = Self { tag: tag.into(), path: path.into(), read_only };
        share.validate()?;
        Ok(share)
    }
}

impl fmt::Display for Share {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}={}", self.tag, if self.read_only { "" } else { ":rw" }, self.path)
    }
}

impl Machine {
    pub fn validate_shares(&self) -> Result<(), Invalid> {
        if self.shares.len() > Share::MAX {
            return Err(Invalid::Share("Choose up to 8 shared folders per machine"));
        }
        let mut seen = HashSet::new();
        for share in &self.shares {
            share.validate()?;
            if !seen.insert(share.tag.to_ascii_lowercase()) || !seen.insert(share.path.clone()) {
                return Err(Invalid::Share("Each shared folder needs its own tag and host folder"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Share;
    use crate::{Definition, Machine, MachineId};

    #[test]
    fn shares_default_to_read_only_and_reject_unsafe_tags_paths_and_duplicates() {
        for input in [
            "",
            "docs",
            "=/srv",
            "docs=",
            "docs=/",
            "docs=///",
            "docs=srv",
            "docs=../srv",
            "-docs=/srv",
            "do cs=/srv",
            "docs,readonly=off=/srv",
            "docs;reboot=/srv",
            "docs:write=/srv",
            "docs=/srv/a\nb",
            "abcdefghijklmnopqrstuvwxyz012345=/srv",
        ] {
            assert!(input.parse::<Share>().is_err(), "accepted {input:?}");
        }
        let docs: Share = "docs=/srv/a,b=c".parse().unwrap();
        assert!(docs.read_only);
        assert_eq!(docs.path, "/srv/a,b=c");
        assert_eq!(docs.to_string(), "docs=/srv/a,b=c");
        assert_eq!(
            docs.mount_command_for(false),
            "sudo mkdir -p /mnt/docs && sudo mount -t 9p -o trans=virtio,version=9p2000.L,ro docs /mnt/docs"
        );
        assert_eq!(
            docs.mount_command_for(true),
            "sudo mkdir -p /mnt/docs && sudo mount -t virtiofs -o ro docs /mnt/docs"
        );
        assert_eq!(docs.mount_command(), docs.mount_command_for(cfg!(target_os = "macos")));
        let work: Share = "work_1:rw=/srv/work".parse().unwrap();
        assert!(!work.read_only && work.mount_command_for(false).contains(",rw work_1 /mnt/work_1"));
        assert!(work.mount_command_for(true).contains("virtiofs -o rw work_1 /mnt/work_1"));
        assert_eq!(work.to_string().parse::<Share>().unwrap(), work);

        let machine = |shares| Machine {
            id: MachineId::new_v4(),
            config: Definition { name: "Lab".into(), ..Default::default() },
            disk: None,
            forwards: vec![],
            shares,
            data_disks: vec![],
            created: None,
        };
        assert!(machine(vec![docs.clone(), work.clone()]).validate_shares().is_ok());
        let other = |tag: &str, path: &str| Share { tag: tag.into(), path: path.into(), read_only: true };
        assert!(machine(vec![docs.clone(), other("DOCS", "/srv/other")]).validate_shares().is_err());
        assert!(machine(vec![docs.clone(), other("copy", "/srv/a,b=c")]).validate_shares().is_err());
        assert!(
            machine((0..9).map(|n| other(&format!("s{n}"), &format!("/srv/{n}"))).collect()).validate_shares().is_err()
        );
    }
}
