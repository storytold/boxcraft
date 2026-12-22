//! Hints only. Never use a media label as a path, a command or permission to boot.
use crate::{Definition, Error, Firmware};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Serialize)]
pub struct SetupPlan {
    pub config: Definition,
    pub volume: Option<String>,
    pub source: &'static str,
    pub boot: Option<crate::guided::BootModes>,
    pub architecture: Option<&'static str>,
    pub guidance: &'static str,
}

fn profile(hint: &str) -> Option<(&'static str, u16, u32, u32)> {
    let hint = hint.to_ascii_lowercase().replace([' ', '-', '_'], "");
    if hint.contains("ubuntu") && hint.contains("server") {
        return Some(("Ubuntu Server", 2, 4096, 30));
    }
    [
        ("freedos", "FreeDOS", 1, 512, 2),
        ("fd14live", "FreeDOS", 1, 512, 2),
        ("msdos", "MS-DOS", 1, 16, 1),
        ("win11", "Windows 11", 4, 8192, 80),
        ("windows11", "Windows 11", 4, 8192, 80),
        ("tiny11", "Windows 11", 4, 8192, 80),
        ("win10", "Windows 10", 2, 4096, 64),
        ("windows10", "Windows 10", 2, 4096, 64),
        ("windowsserver", "Windows Server", 4, 8192, 80),
        ("ubuntu", "Ubuntu", 2, 4096, 40),
        ("fedora", "Fedora", 2, 4096, 40),
        ("debian", "Debian", 2, 2048, 30),
        ("linuxmint", "Linux Mint", 2, 4096, 40),
        ("opensuse", "openSUSE", 2, 4096, 40),
        ("leap16", "openSUSE", 2, 4096, 40), // the Leap 16 discs are labelled Install-Leap-16.x
        ("archlinux", "Arch Linux", 2, 2048, 30),
        ("alpine", "Alpine Linux", 1, 1024, 8),
        ("freebsd", "FreeBSD", 2, 2048, 30),
        ("rhel", "Red Hat Enterprise Linux", 2, 4096, 40),
    ]
    .into_iter()
    .find(|(needle, ..)| hint.contains(needle))
    .map(|(_, os, cpus, memory, disk)| (os, cpus, memory, disk))
}

fn architecture(hint: &str) -> Option<&'static str> {
    let hint = hint.to_ascii_lowercase();
    if hint.contains("arm64") || hint.contains("aarch64") || hint.split('_').any(|part| part == "a64fre") {
        Some("aarch64")
    } else if ["amd64", "x86_64", "x64"].iter().any(|s| hint.contains(s)) {
        Some("x86_64")
    } else if ["i386", "i486", "i586", "i686", "x86", "32bit"].iter().any(|s| hint.contains(s)) {
        Some("x86")
    } else {
        None
    }
}

pub fn plan_install(path: &Path) -> Result<SetupPlan, Error> {
    let volume = boxcraft_io::volume_id(path)?;
    let boot = crate::guided::boot_modes(path);
    let filename = path.file_stem().unwrap_or_default().to_string_lossy();
    let (preset, source) = if let Some(preset) = volume.as_deref().and_then(profile) {
        (Some(preset), "ISO volume label")
    } else if let Some(preset) = profile(&filename) {
        (Some(preset), "ISO filename")
    } else {
        (None, "Manual setup")
    };
    let architecture = if matches!(preset, Some(("FreeDOS" | "MS-DOS", ..))) {
        Some("x86")
    } else {
        volume.as_deref().and_then(architecture).or_else(|| architecture(&filename))
    };
    let defaults = Definition::default();
    let (guest, cpus, memory_mib, disk_gib) =
        preset.unwrap_or(("Other", defaults.cpus, defaults.memory_mib, defaults.disk_gib));
    // On Linux, guided setup installs 64-bit Windows 11: on UEFI with Secure Boot firmware and a TPM when
    // this host has both, which passes Setup's own checks, and otherwise on BIOS with those checks skipped.
    let guided_windows = cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && guest == "Windows 11"
        && !matches!(architecture, Some("aarch64" | "x86"));
    // Enrolled keys when the host ships them: that is what enforces signatures.
    let secure_boot = [crate::SecureBoot::Enforcing, crate::SecureBoot::Capable]
        .into_iter()
        .find(|mode| guided_windows && crate::tpm_available().is_ok() && crate::secure_boot_available(*mode).is_ok())
        .unwrap_or_default();
    let mac_arm = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    // On an Apple silicon Mac an Arm64 QEMU disk gets a TPM when swtpm is installed. Windows Setup
    // checks for one, so Arm64 Windows 11 media gets it whenever this Mac can give it.
    let mac_windows = mac_arm && guest == "Windows 11" && architecture == Some("aarch64");
    let mac_tpm = mac_windows
        && crate::tpm_for(&Definition { architecture: crate::Architecture::Aarch64, ..Definition::default() }).is_ok();
    let guidance = match (guest, architecture) {
        ("FreeDOS" | "MS-DOS", _) => "Legacy PC with BIOS. Use bootable CD media for this session.",
        ("Windows 11", Some("x86")) => {
            "This looks like 32-bit x86 media. Windows 11 requires a 64-bit installer, UEFI, Secure Boot and TPM 2.0."
        }
        ("Windows 11", _) if secure_boot == crate::SecureBoot::Enforcing => {
            "Windows 11 requires UEFI, Secure Boot and TPM 2.0. This computer has Secure Boot firmware with enrolled keys and swtpm, so these settings use them and Windows Setup runs its own checks."
        }
        ("Windows 11", _) if secure_boot == crate::SecureBoot::Capable => {
            "Windows 11 requires UEFI, Secure Boot and TPM 2.0. This computer has Secure Boot firmware and swtpm, so these settings use them and Windows Setup runs its own checks. The firmware has no keys enrolled, so it enforces no signatures."
        }
        ("Windows 11", _) if guided_windows => {
            "Windows 11 requires UEFI, Secure Boot and TPM 2.0. This computer lacks Secure Boot firmware or swtpm, so these settings use BIOS, where guided setup can install stock English (United States) media and tells Windows Setup to skip those checks."
        }
        // On an Apple silicon Mac, guided setup installs Arm64 media on an Arm64 QEMU disk machine.
        ("Windows 11", Some("aarch64")) if mac_tpm => {
            "Windows 11 requires UEFI, Secure Boot and TPM 2.0. On this Mac, with QEMU installed, guided setup (Create and Install… on the New machine page, or `boxcraft-cli install`) can install stock English (United States) Arm64 media on an Arm64 UEFI machine. These settings give it a TPM 2.0 device from swtpm, which Windows Setup checks itself. QEMU has no Secure Boot firmware for Arm, so Setup is told to skip that check. It also adds the VirtIO drivers Windows lacks for this machine's network adapter and graphics."
        }
        ("Windows 11", Some("aarch64")) if mac_arm => {
            "Windows 11 requires UEFI, Secure Boot and TPM 2.0. On this Mac, with QEMU installed, guided setup (Create and Install… on the New machine page, or `boxcraft-cli install`) can install stock English (United States) Arm64 media on an Arm64 UEFI machine. This Mac has no swtpm for a TPM 2.0 device: install it with `brew install swtpm` and choose this ISO again, or Setup is told to skip its TPM check too. QEMU has no Secure Boot firmware for Arm, so Setup is told to skip that check. It also adds the VirtIO drivers Windows lacks for this machine's network adapter and graphics."
        }
        ("Windows 11", _) if mac_arm => {
            "Plan for UEFI, Secure Boot and TPM 2.0. On this Mac, guided setup installs Windows 11 from Arm64 media only."
        }
        ("Windows 11", Some("aarch64")) if cfg!(all(target_os = "linux", target_arch = "x86_64")) => {
            "Plan for UEFI, Secure Boot and TPM 2.0. On this computer, guided setup installs Windows 11 from 64-bit x86 media only."
        }
        ("Windows 11", _) => {
            "Plan for UEFI, Secure Boot and TPM 2.0. This release cannot install Windows 11 on this computer."
        }
        (_, Some("aarch64")) => "Arm64 media suggested. Use an Arm64 host with native UEFI support.",
        ("Other", _) => "Unknown installer. Enter a name and check the guest OS and hardware.",
        _ => "Review these suggestions. Saving creates a definition only.",
    };
    let name = if preset.is_some() { guest.to_owned() } else { String::new() };
    let firmware = match (guest, architecture) {
        _ if !secure_boot.is_off() => Firmware::Uefi,
        _ if guided_windows => Firmware::Bios,
        ("Windows 11", _) | (_, Some("aarch64")) => Firmware::Uefi,
        (_, Some("x86")) => Firmware::Bios,
        _ => Firmware::Auto,
    };
    let config = Definition {
        name,
        guest: guest.into(),
        cpus,
        memory_mib,
        disk_gib,
        firmware,
        secure_boot,
        tpm: !secure_boot.is_off() || mac_tpm,
        architecture: architecture.and_then(|a| a.parse().ok()).unwrap_or_default(),
        ..defaults
    };
    Ok(SetupPlan { config, volume, source, architecture, boot, guidance })
}
