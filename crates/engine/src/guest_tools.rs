//! Install hints for the guest packages QEMU features rely on. Advice only: nothing here probes a guest.
use serde::Serialize;

/// What each package does inside a QEMU guest.
pub const PACKAGES: &[(&str, &str)] = &[
    (
        "qemu-guest-agent",
        "lets the host ask the guest for a clean shutdown, its network addresses and a filesystem freeze",
    ),
    ("spice-vdagent", "shares the clipboard and resizes the guest display over a SPICE agent channel"),
];

/// Shown wherever the commands are shown, so no client implies more than this.
pub const SCOPE: &str = "BoxCraft only detects a qemu-guest-agent that answers in a running disk guest, and never spice-vdagent. A feature that needs one also needs its channel on the virtual machine.";

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GuestTools {
    pub family: &'static str,
    /// Run inside the guest, one command per line.
    pub commands: &'static str,
    pub note: &'static str,
}

// First match wins, so Silverblue is caught before Fedora.
const FAMILIES: &[(&[&str], GuestTools)] = &[
    (
        &["silverblue", "nixos"],
        GuestTools { family: "", commands: "", note: "" }, // shortcut: image-based distros get no commands, add rows when verified in a guest
    ),
    (
        &["debian", "ubuntu", "mint"],
        GuestTools {
            family: "Debian and Ubuntu",
            commands: "sudo apt install qemu-guest-agent spice-vdagent",
            note: "",
        },
    ),
    (
        &["fedora", "rhel", "red hat", "rocky", "alma", "centos"],
        GuestTools {
            family: "Fedora and RHEL family",
            commands: "sudo dnf install qemu-guest-agent spice-vdagent",
            note: "",
        },
    ),
    (
        &["arch"],
        GuestTools {
            family: "Arch Linux",
            commands: "sudo pacman -S qemu-guest-agent spice-vdagent\nsudo systemctl enable qemu-guest-agent",
            note: "",
        },
    ),
    (
        &["alpine"],
        GuestTools {
            family: "Alpine Linux",
            commands: "apk add qemu-guest-agent spice-vdagent\nrc-update add qemu-guest-agent",
            note: "Run as root. spice-vdagent is in the community repository.",
        },
    ),
    (
        &["suse"],
        GuestTools { family: "openSUSE", commands: "sudo zypper install qemu-guest-agent spice-vdagent", note: "" },
    ),
    (
        &["windows"],
        GuestTools {
            family: "Windows",
            commands: "Invoke-WebRequest https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/latest-virtio/virtio-win-guest-tools.exe -OutFile virtio-win-guest-tools.exe\n.\\virtio-win-guest-tools.exe",
            note: "Run in PowerShell inside the guest. The virtio-win guest tools installer adds the QEMU guest agent, the SPICE agent and virtio drivers.",
        },
    ),
];

/// Commands for the machine's guest label, or None when the label names no family with a known package manager.
pub fn guest_tools(guest: &str) -> Option<&'static GuestTools> {
    let label = guest.to_lowercase();
    let (_, tools) = FAMILIES.iter().find(|(keys, _)| keys.iter().any(|key| label.contains(key)))?;
    (!tools.commands.is_empty()).then_some(tools)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_map_to_families() {
        for (label, family, command) in [
            ("Ubuntu Server", "Debian and Ubuntu", "apt install"),
            ("Linux Mint", "Debian and Ubuntu", "apt install"),
            ("Fedora", "Fedora and RHEL family", "dnf install"),
            ("Rocky Linux", "Fedora and RHEL family", "dnf install"),
            ("Arch Linux", "Arch Linux", "pacman -S"),
            ("Alpine Linux", "Alpine Linux", "apk add"),
            ("openSUSE Tumbleweed", "openSUSE", "zypper install"),
            ("Windows 11", "Windows", "virtio-win-guest-tools.exe"),
        ] {
            let tools = guest_tools(label).unwrap_or_else(|| panic!("{label}"));
            assert_eq!(tools.family, family);
            assert!(tools.commands.contains(command), "{label}");
        }
        // No guessing: unknown, generic and image-based labels get no commands.
        for label in ["Other", "Linux", "FreeBSD", "FreeDOS", "Fedora Silverblue", "NixOS", ""] {
            assert_eq!(guest_tools(label), None, "{label}");
        }
        for (_, tools) in FAMILIES.iter().filter(|(_, tools)| !tools.commands.is_empty()) {
            assert!(PACKAGES.iter().all(|(name, _)| tools.family == "Windows" || tools.commands.contains(name)));
        }
    }
}
