//! Install hints for the guest packages QEMU features rely on, or on Windows for Hyper-V's guest daemons.
//! Advice only: nothing here probes a guest.
use serde::Serialize;

/// What each package does inside a guest of this host's hypervisor.
pub const PACKAGES: &[(&str, &str)] = if cfg!(target_os = "windows") { HYPERV_PACKAGES } else { QEMU_PACKAGES };

const QEMU_PACKAGES: &[(&str, &str)] = &[
    (
        "qemu-guest-agent",
        "lets the host ask the guest for a clean shutdown, its network addresses and a filesystem freeze",
    ),
    ("spice-vdagent", "shares the clipboard and resizes the guest display over a SPICE agent channel"),
];

// The display, keyboard, mouse, network, time and shutdown drivers are in the Linux kernel and need no package.
const HYPERV_PACKAGES: &[(&str, &str)] = &[
    ("hv_kvp_daemon", "tells Hyper-V the guest's OS, hostname and IP addresses, which the machine details then show"),
    (
        "hv_fcopy_uio_daemon",
        "receives a file dropped on the console. The Debian and Alpine packages below do not include one that works, so build it from tools/hv in the kernel source",
    ),
];

/// Shown wherever the commands are shown, so no client implies more than this.
pub const SCOPE: &str = if cfg!(target_os = "windows") { HYPERV_SCOPE } else { QEMU_SCOPE };

const HYPERV_SCOPE: &str = "BoxCraft only detects a key-value daemon that reports in a running guest. Current Linux kernels and Windows include the Hyper-V drivers themselves.";

const QEMU_SCOPE: &str = "BoxCraft only detects a qemu-guest-agent that answers in a running disk guest, and never spice-vdagent. A feature that needs one also needs its channel on the virtual machine.";

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GuestTools {
    pub family: &'static str,
    /// Run inside the guest, one command per line.
    pub commands: &'static str,
    pub note: &'static str,
}

// Only what was installed and seen reporting in a guest on Hyper-V.
const HYPERV_FAMILIES: &[(&[&str], GuestTools)] = &[
    (
        &["debian"],
        GuestTools {
            family: "Debian",
            commands: "sudo apt install hyperv-daemons",
            note: "The package starts hv_kvp_daemon at once and at every boot.",
        },
    ),
    (
        &["alpine"],
        GuestTools {
            family: "Alpine Linux",
            commands: "apk add hvtools\nrc-update add hv_kvp_daemon\nrc-service hv_kvp_daemon start",
            note: "Run as root.",
        },
    ),
];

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
            note: "On minimal Debian installs, start the agent immediately with `sudo systemctl start qemu-guest-agent` or reboot.",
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
            commands: "apk add qemu-guest-agent spice-vdagent\nrc-update add qemu-guest-agent\nrc-service qemu-guest-agent start",
            note: "Run as root. Both packages are in the community repository (enable with `setup-apkrepos -c -1`).",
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
    tools_from(if cfg!(target_os = "windows") { HYPERV_FAMILIES } else { FAMILIES }, guest)
}

fn tools_from(families: &'static [(&[&str], GuestTools)], guest: &str) -> Option<&'static GuestTools> {
    let label = guest.to_lowercase();
    let (_, tools) = families.iter().find(|(keys, _)| keys.iter().any(|key| label.contains(key)))?;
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
            let tools = tools_from(FAMILIES, label).unwrap_or_else(|| panic!("{label}"));
            assert_eq!(tools.family, family);
            assert!(tools.commands.contains(command), "{label}");
        }
        // No guessing: unknown, generic and image-based labels get no commands.
        for label in ["Other", "Linux", "FreeBSD", "FreeDOS", "Fedora Silverblue", "NixOS", ""] {
            assert_eq!(tools_from(FAMILIES, label), None, "{label}");
            assert_eq!(tools_from(HYPERV_FAMILIES, label), None, "{label}");
        }
        for (_, tools) in FAMILIES.iter().filter(|(_, tools)| !tools.commands.is_empty()) {
            assert!(QEMU_PACKAGES.iter().all(|(name, _)| tools.family == "Windows" || tools.commands.contains(name)));
        }
        // On a Hyper-V host the same labels name Hyper-V's daemon package, and unverified families get nothing.
        for (label, command) in [("Debian 13", "apt install hyperv-daemons"), ("Alpine Linux", "apk add hvtools")] {
            assert!(tools_from(HYPERV_FAMILIES, label).unwrap().commands.contains(command), "{label}");
        }
        for label in ["Ubuntu Server", "Fedora", "Windows 11"] {
            assert_eq!(tools_from(HYPERV_FAMILIES, label), None, "{label}");
        }
        assert_eq!(
            guest_tools("Debian").is_some_and(|tools| tools.commands.contains("hyperv")),
            cfg!(target_os = "windows")
        );
    }
}
